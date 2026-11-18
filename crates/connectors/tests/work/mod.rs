//! A coding conversation's calls: Claude Code and Codex working with their own tools in a
//! conversation's folders, each mode's arguments and policies, approvals asked and answered
//! (granted, denied, withdrawn), a stop while one waits, a message steered mid-call. Against the
//! fakes of `fake_cli::work`: no real CLI, no subscription.

mod claude;
mod codex;
mod monitor;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alpaa_connectors::CliConfig;
use alpaa_core::{
    Answer, Approval, Ask, Block, BoxFuture, Decision, Mode, Pick, Questions, Say, ToolHost,
    ToolSpec, Work,
};
use serde_json::Value;

use crate::{SYSTEM, Test};

pub const TESTS: &[Test] = &[
    (
        "claude: send now interrupts an active reply and continues in the same session",
        || Box::pin(claude::send_now()),
    ),
    (
        "claude: a conversation's folders, in each mode's permission mode",
        || Box::pin(claude::in_folders()),
    ),
    ("claude: an approval asked and granted", || {
        Box::pin(claude::granted())
    }),
    (
        "claude: a1pa's tools load upfront, never deferred behind its tool search",
        || Box::pin(claude::upfront()),
    ),
    ("claude: an approval asked and denied", || {
        Box::pin(claude::denied())
    }),
    (
        "claude: a message sent while an approval waits answers it, in the same turn",
        || Box::pin(claude::answered()),
    ),
    (
        "claude: a card answered by a message the call could not take ends the turn calmly",
        || Box::pin(claude::answered_with_nothing_held()),
    ),
    ("claude: a request taken back is withdrawn", || {
        Box::pin(claude::withdrawn())
    }),
    (
        "claude: a stop while an approval waits ends the call at once",
        || Box::pin(claude::stop()),
    ),
    (
        "claude: work left running holds its process, read and stopped there",
        || Box::pin(claude::background_stopped()),
    ),
    (
        "claude: work that ends by itself after its turn is reported once",
        || Box::pin(claude::background_ends()),
    ),
    (
        "claude: live monitor observations are delivered once and final usage is drained",
        || Box::pin(monitor::observations()),
    ),
    (
        "claude: work ended first is reported at once, a turn of its own interrupted",
        || Box::pin(claude::background_two()),
    ),
    (
        "claude: a subagent left in the background goes on in its thread, then is reported",
        || Box::pin(claude::background_agent()),
    ),
    (
        "codex: a turn through the app server, in each mode's policies",
        || Box::pin(codex::in_folders()),
    ),
    ("codex: an approval asked and granted", || {
        Box::pin(codex::granted())
    }),
    ("codex: an approval asked and denied", || {
        Box::pin(codex::denied())
    }),
    (
        "codex: a stop while an approval waits ends the call at once",
        || Box::pin(codex::stop()),
    ),
    ("codex: a message handed mid-call is steered in", || {
        Box::pin(codex::steer())
    }),
    (
        "codex: a usage limit in a coding turn is Limit, with the windows",
        || Box::pin(codex::limit()),
    ),
    (
        "claude: two approvals at once, one delivered twice and taken back",
        || Box::pin(claude::two()),
    ),
    (
        "codex: two approvals at once, one resolved elsewhere",
        || Box::pin(codex::two()),
    ),
    (
        "codex: a command allowed for the turn covers the next one",
        || Box::pin(codex::again()),
    ),
    (
        "codex: a steer refused after its turn ended goes on in a next turn",
        || Box::pin(codex::steer_late()),
    ),
    (
        "claude: in Auto, what Claude Code still asks is approved",
        || Box::pin(claude::auto()),
    ),
    (
        "claude: in full access, its own removal check is approved, a rule of the user's asked",
        || Box::pin(claude::removal()),
    ),
    (
        "claude: full access refused by settings never falls back",
        || Box::pin(claude::no_bypass()),
    ),
    (
        "claude: full access refused to root never falls back",
        || Box::pin(claude::root()),
    ),
    (
        "codex: with no window read, a limit lifts when its words say",
        || Box::pin(codex::limit_unread()),
    ),
    (
        "codex: credit Codex tags as a usage limit is Credit, as on every path",
        || Box::pin(codex::credit()),
    ),
    (
        "codex: a conversation's calls resume one thread of their own, opening only",
        || Box::pin(codex::resumed()),
    ),
    ("codex: a resume refused starts a fresh thread", || {
        Box::pin(codex::resume_refused())
    }),
    (
        "codex: a thread resumed with turns of its own gives way to a fresh one",
        || Box::pin(codex::resume_with_turns()),
    ),
    (
        "codex: its own sub-agents' threads are taken off once the call is over",
        || Box::pin(codex::sub_agents_tidied()),
    ),
    ("codex: a folder that can't be opened is an outage", || {
        Box::pin(codex::gone())
    }),
    ("claude: a folder that can't be opened is an outage", || {
        Box::pin(claude::gone())
    }),
    (
        "codex: a limit of one model's own is named by that model",
        || Box::pin(codex::model_limit()),
    ),
    (
        "claude: the view's mark goes to Claude Code with the blocks",
        || Box::pin(claude::marked()),
    ),
    (
        "claude: its own question goes to the user, whatever the mode, and back with the answer",
        || Box::pin(claude::question()),
    ),
    (
        "codex: its own question goes to the user and back by its id",
        || Box::pin(codex::question()),
    ),
];

/// Set when the wait it guards is dropped.
struct Gone(Arc<AtomicBool>);

impl Drop for Gone {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// A set of background work the CLI told, with its control.
type Told = (Vec<alpaa_core::Job>, Arc<dyn alpaa_core::JobControl>);

/// Our tools, in a conversation linked to folders, with a user who answers `answer` (None: who
/// never answers) after `delay`, but never about the tool `never`.
pub struct Coding {
    work: Work,
    answer: Option<Decision>,
    delay: Duration,
    never: Option<&'static str>,
    asked: Mutex<Vec<Approval>>,
    /// The questions the CLI asked the user, each answered with its recommended choice.
    questioned: Mutex<Vec<Questions>>,
    /// The modes the CLI told it ran in, in place of the conversation's.
    ran: Mutex<Vec<Mode>>,
    gone: Arc<AtomicBool>,
    /// The conversation's key, for a provider whose cache follows a session.
    conversation: Option<String>,
    /// Each set of background work the CLI told, with its control.
    jobs: Mutex<Vec<Told>>,
    /// The reports of work that ended by itself after its turn.
    reports: Mutex<Vec<String>>,
    /// What the CLI's own subagents told.
    subagents: Mutex<Vec<alpaa_core::Subagent>>,
}

impl Coding {
    pub fn new(folders: &[PathBuf], mode: Mode, answer: Option<Decision>) -> Arc<Coding> {
        Coding::slow(folders, mode, answer, Duration::ZERO, None)
    }

    pub fn slow(
        folders: &[PathBuf],
        mode: Mode,
        answer: Option<Decision>,
        delay: Duration,
        never: Option<&'static str>,
    ) -> Arc<Coding> {
        Arc::new(Coding {
            work: Work::new(folders.to_vec(), mode).expect("a folder"),
            answer,
            delay,
            never,
            asked: Mutex::new(Vec::new()),
            questioned: Mutex::new(Vec::new()),
            ran: Mutex::new(Vec::new()),
            gone: Arc::new(AtomicBool::new(false)),
            conversation: None,
            jobs: Mutex::default(),
            reports: Mutex::default(),
            subagents: Mutex::default(),
        })
    }

    /// The same, with a1pa's skills in plugin folder `skills`.
    pub fn skilled(folders: &[PathBuf], mode: Mode, skills: PathBuf) -> Arc<Coding> {
        Arc::new(Coding {
            work: Work::new(folders.to_vec(), mode)
                .expect("a folder")
                .with_skills(skills),
            answer: Some(Decision::Allow),
            delay: Duration::ZERO,
            never: None,
            asked: Mutex::new(Vec::new()),
            questioned: Mutex::new(Vec::new()),
            ran: Mutex::new(Vec::new()),
            gone: Arc::new(AtomicBool::new(false)),
            conversation: None,
            jobs: Mutex::default(),
            reports: Mutex::default(),
            subagents: Mutex::default(),
        })
    }

    /// The same, in a conversation whose calls share `key`.
    pub fn of(folders: &[PathBuf], mode: Mode, key: &str) -> Arc<Coding> {
        Arc::new(Coding {
            work: Work::new(folders.to_vec(), mode).expect("a folder"),
            answer: Some(Decision::Allow),
            delay: Duration::ZERO,
            never: None,
            asked: Mutex::new(Vec::new()),
            questioned: Mutex::new(Vec::new()),
            ran: Mutex::new(Vec::new()),
            gone: Arc::new(AtomicBool::new(false)),
            conversation: Some(key.to_string()),
            jobs: Mutex::default(),
            reports: Mutex::default(),
            subagents: Mutex::default(),
        })
    }

    pub fn asked(&self) -> Vec<Approval> {
        self.asked.lock().expect("the approvals").clone()
    }

    pub fn questioned(&self) -> Vec<Questions> {
        self.questioned.lock().expect("the questions").clone()
    }

    /// Whether a wait it never answered was dropped: what showed it went away.
    pub fn ran(&self) -> Vec<Mode> {
        self.ran.lock().expect("the modes").clone()
    }

    /// The sets of background work told so far, the last with its control.
    pub fn jobs(
        &self,
    ) -> (
        Vec<Vec<alpaa_core::Job>>,
        Option<Arc<dyn alpaa_core::JobControl>>,
    ) {
        let told = self.jobs.lock().expect("the jobs");
        let sets = told.iter().map(|(j, _)| j.clone()).collect();
        (sets, told.last().map(|(_, c)| Arc::clone(c)))
    }

    pub fn reports(&self) -> Vec<String> {
        self.reports.lock().expect("the reports").clone()
    }

    /// What the CLI's own subagents told so far, in words.
    pub fn subagents(&self) -> Vec<String> {
        use alpaa_core::Subagent as S;
        let told = self.subagents.lock().expect("the subagents");
        told.iter()
            .map(|t| match t {
                S::Started {
                    call, background, ..
                } => format!("start {call} {background}"),
                S::Background { call } => format!("background {call}"),
                S::Resumed { call, .. } => format!("resumed {call}"),
                S::Entry { call, text, .. } => format!("entry {call}: {text}"),
                S::Ended { call, ok } => format!("ended {call} {ok}"),
                S::Usage { call, .. } => format!("usage {call}"),
            })
            .collect()
    }

    pub fn gone(&self) -> bool {
        self.gone.load(Ordering::SeqCst)
    }
}

impl ToolHost for Coding {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _name: String, _input: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused: the CLI runs the tools") })
    }

    fn mcp_url(&self) -> Option<String> {
        Some("http://127.0.0.1:1/mcp".into())
    }

    fn work(&self) -> Option<Work> {
        Some(self.work.clone())
    }

    fn ran_in(&self, mode: Mode) {
        self.ran.lock().expect("the modes").push(mode);
    }

    fn jobs(
        &self,
        _source: u64,
        jobs: Vec<alpaa_core::Job>,
        control: Arc<dyn alpaa_core::JobControl>,
    ) {
        self.jobs.lock().expect("the jobs").push((jobs, control));
    }

    fn job_ended(&self, report: String) {
        self.reports.lock().expect("the reports").push(report);
    }

    fn subagent(&self, told: alpaa_core::Subagent) {
        self.subagents.lock().expect("the subagents").push(told);
    }

    fn conversation(&self) -> Option<String> {
        self.conversation.clone()
    }

    fn ask_user(&self, questions: Questions) -> BoxFuture<'static, Option<Vec<Answer>>> {
        let answers = questions
            .questions
            .iter()
            .map(|q| Answer::Picked(q.recommended()))
            .collect();
        self.questioned
            .lock()
            .expect("the questions")
            .push(questions);
        Box::pin(async move { Some(answers) })
    }

    fn approve(&self, approval: Approval) -> BoxFuture<'static, Decision> {
        let answer = self
            .answer
            .filter(|_| Some(approval.tool.as_str()) != self.never);
        self.asked.lock().expect("the approvals").push(approval);
        let delay = self.delay;
        let gone = answer.is_none().then(|| Gone(self.gone.clone()));
        Box::pin(async move {
            let _gone = gone;
            match answer {
                Some(decision) => {
                    tokio::time::sleep(delay).await;
                    decision
                }
                None => std::future::pending().await,
            }
        })
    }
}

/// A picture an API takes in no such type (a bitmap): a CLI gets it made a PNG.
pub fn bitmap() -> alpaa_core::Img {
    let mut bmp = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut bmp, image::ImageFormat::Bmp)
        .unwrap();
    alpaa_core::Img {
        mime: "image/bmp".into(),
        data: Arc::from(bmp.into_inner()),
    }
}

pub fn ask_in(model: &str, text: &str, tools: &Arc<Coding>) -> Ask {
    Ask {
        pick: Pick {
            connector: "test".into(),
            model: model.into(),
            effort: Some("low".into()),
            speed: None,
        },
        system: SYSTEM.into(),
        blocks: vec![Block::new(text, true)],
        imgs: Vec::new(),
        tools: Some(tools.clone() as Arc<dyn ToolHost>),
        foreground: true,
    }
}

/// A conversation's two folders, made for `name`: its working directory, and one beside it.
pub fn folders(name: &str) -> Vec<PathBuf> {
    let root = tempfile::named(&format!("work-{name}")).expect("the folders' name");
    let dirs = vec![root.join("proj"), root.join("lib")];
    for d in &dirs {
        std::fs::create_dir_all(d).expect("a folder");
    }
    dirs
}

pub fn clean(folders: &[PathBuf], cfg: &CliConfig) {
    if let Some(root) = folders.first().and_then(|f| f.parent()) {
        let _ = std::fs::remove_dir_all(root);
    }
    let _ = std::fs::remove_dir_all(&cfg.config_dir);
}

pub fn same(a: &str, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn recorded(dir: &Path, name: &str) -> Value {
    let text = std::fs::read_to_string(dir.join(name)).expect("what the fake recorded");
    serde_json::from_str(&text).expect("its JSON")
}

pub fn after<'a>(args: &'a Value, flag: &str) -> Option<&'a str> {
    let args = args.as_array()?;
    let at = args.iter().position(|a| a == flag)?;
    args.get(at + 1)?.as_str()
}

pub fn has(args: &Value, flag: &str) -> bool {
    args.as_array().is_some_and(|a| a.iter().any(|x| x == flag))
}

/// Stops the call once its approval waits (a stop while one waits is what is tested), the
/// moment kept in `stopped`: with every test running at once, a CLI may take more than a fixed
/// moment to ask.
pub fn stop_once_asked(
    stop: tokio_util::sync::CancellationToken,
    tools: Arc<Coding>,
    stopped: crate::Stopped,
) {
    tokio::spawn(async move {
        let start = std::time::Instant::now();
        let waiting = || tools.asked.lock().expect("the approvals").is_empty();
        while waiting() && start.elapsed() < Duration::from_secs(20) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        stopped.now(&stop);
    });
}
