//! The real trial of Claude Code's own questions (`AskUserQuestion`) answered as a1pa's cards
//! answer them: a throwaway git repository under the system's temp folder, a few minimal turns,
//! each answered otherwise than the model recommends, so an answer lost shows (the file made is
//! the recommended one, or none).

use std::path::Path;
use std::sync::{Arc, Mutex};

use alpaa_core::{
    Answer, Approval, BoxFuture, Decision, Mode, Provider, Questions, Say, ToolHost, ToolSpec,
    Usage, Work,
};
use serde_json::Value;

use super::{Moves, ask, clip, turn};

/// How the trial answers a request's questions.
type Script = fn(&Questions) -> Option<Vec<Answer>>;

/// The user of the trial: allows every tool, answers the questions by its script.
struct Asker {
    work: Work,
    script: Script,
    asked: Mutex<Vec<Questions>>,
}

impl ToolHost for Asker {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _: String, _: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused") })
    }

    fn work(&self) -> Option<Work> {
        Some(self.work.clone())
    }

    fn approve(&self, a: Approval) -> BoxFuture<'static, Decision> {
        println!(
            "    APPROVAL {:?} {} | {}",
            a.need,
            a.tool,
            clip(&a.what, 120)
        );
        Box::pin(async { Decision::Allow })
    }

    fn ask_user(&self, questions: Questions) -> BoxFuture<'static, Option<Vec<Answer>>> {
        for q in &questions.questions {
            let choices: Vec<String> = q
                .choices
                .iter()
                .map(|c| match c.recommended {
                    true => format!("{} [recommended]", c.label),
                    false => c.label.clone(),
                })
                .collect();
            println!(
                "    QUESTION {:?} (multi {}): {}",
                q.text,
                q.multi,
                choices.join(" | ")
            );
        }
        let answers = (self.script)(&questions);
        println!("    ANSWERED {answers:?}");
        if let Ok(mut asked) = self.asked.lock() {
            asked.push(questions);
        }
        Box::pin(async move { answers })
    }
}

/// The last choice the model does not recommend (the last one when it recommends none).
fn not_recommended(questions: &Questions) -> Option<Vec<Answer>> {
    let q = questions.questions.first()?;
    let at = (0..q.choices.len())
        .rev()
        .find(|&k| !q.choices[k].recommended)?;
    Some(vec![Answer::Picked(vec![at])])
}

/// The user's own words, a file the model never offered.
fn own_words(questions: &Questions) -> Option<Vec<Answer>> {
    questions.questions.first()?;
    Some(vec![Answer::Own("delta.txt".into())])
}

/// Every choice the model does not recommend.
fn all_but_recommended(questions: &Questions) -> Option<Vec<Answer>> {
    let q = questions.questions.first()?;
    let at: Vec<usize> = (0..q.choices.len())
        .filter(|&k| !q.choices[k].recommended)
        .collect();
    Some(vec![Answer::Picked(at)])
}

fn files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".txt") && !matches!(n.as_str(), "a.txt" | "b.txt"))
        .collect();
    out.sort();
    out
}

pub(super) async fn question(p: &dyn Provider, model: &str, dir: &Path) {
    println!("\n######## Claude Code ({model}), its own questions answered as the cards do");
    let mut usage = Usage::default();
    let runs: [(&str, Mode, Script, &str, &[&str]); 3] = [
        (
            "one choice, not the recommended one, full access",
            Mode::Full,
            not_recommended,
            "Use your AskUserQuestion tool now to ask me one question: which file to create, \
             with exactly two options, alpha.txt (your recommendation) and beta.txt. Then, with \
             your tools, create the file I picked in this folder, containing the word ok, and \
             reply with only its name.",
            &["beta.txt"],
        ),
        (
            "the user's own words, auto",
            Mode::Auto,
            own_words,
            "Use your AskUserQuestion tool now to ask me one question: which file to create, \
             with exactly two options, gamma.txt (your recommendation) and epsilon.txt. Then, \
             with your tools, create the file named by my answer in this folder, containing the \
             word ok, and reply with only its name.",
            &["delta.txt"],
        ),
        (
            "several choices, full access",
            Mode::Full,
            all_but_recommended,
            "Use your AskUserQuestion tool now to ask me one question with multiSelect true: \
             which files to create, with exactly three options, one.txt (your recommendation), \
             two.txt and three.txt. Then, with your tools, create each file I picked in this \
             folder, containing the word ok, and reply with only their names.",
            &["three.txt", "two.txt"],
        ),
    ];
    let mut lost = 0;
    for (name, mode, script, text, want) in runs {
        let before = files(dir);
        let host = Arc::new(Asker {
            work: Work::new(vec![dir.to_path_buf()], mode).expect("a folder"),
            script,
            asked: Mutex::new(Vec::new()),
        });
        let mut a = ask(model, text, None);
        a.tools = Some(Arc::clone(&host) as Arc<dyn ToolHost>);
        a.foreground = true;
        turn(p, name, a, Moves::default(), &mut usage).await;
        let made: Vec<String> = files(dir)
            .into_iter()
            .filter(|f| !before.contains(f))
            .collect();
        let asked = host.asked.lock().map(|a| a.len()).unwrap_or(0);
        let ok = made == want;
        if !ok {
            lost += 1;
        }
        println!(
            "    RESULT {}: asked {asked} time(s), made {made:?}, wanted {want:?}",
            if ok { "kept" } else { "LOST OR OTHER" }
        );
    }
    println!("\n  answers lost or not followed: {lost} of 3; usage {usage:?}");
}
