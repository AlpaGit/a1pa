//! Which rules the shared file does not say yet (docs/CONNECTORS.md §6.22, decided 2026-11-12): a
//! light model of the user's connectors reads the shared file and the rules a tool keeps alone,
//! and names those it does not say, in any words. A comparison word for word would find nearly
//! every memory missing: a memory says a rule in its own words. Each rule is judged once while
//! its text and the shared file are the same, every rule again, in one call, once the file
//! changed outside a1pa (`Verdicts`);
//! nothing is sent while no rule is to judge (no memory, nothing new). A failed judgment is
//! asked again a while later, never in a loop.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Ask, Block, Pick};
use parking_lot::Mutex;

use super::ToolRule;
use super::verdicts::Verdicts;
use crate::Inner;
use crate::auxiliary::Tier;
use crate::commit_msg::ask_once;

/// How long a judgment that found no model to answer waits before it is asked again.
const AGAIN: Duration = Duration::from_secs(15 * 60);

/// The judge's instructions, the same for every call.
const SYSTEM: &str = "You compare a project's instruction file with rules kept elsewhere about \
the same project. A rule is said when the file already states it, or something that covers it, in \
any words. Reply with the numbers of the rules the file does not say yet, separated by commas, or \
with the single word none. Write nothing else.";

/// The rules of one folder to judge, against its shared file.
pub(crate) struct Pending {
    pub folder: PathBuf,
    pub shared: String,
    /// Every rule the folder keeps in one tool only now, and those of them to judge.
    pub held: Vec<ToolRule>,
    pub to_judge: Vec<ToolRule>,
}

/// A folder's last judgment: when it began or failed, the print of the texts it judged, and
/// whether it is at work.
struct Tried {
    at: Instant,
    print: u64,
    working: bool,
}

/// The print of the rules a judgment reads: the same rules failing again are told apart.
fn print_of(rules: &[ToolRule]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for r in rules {
        r.text.hash(&mut h);
    }
    h.finish()
}

/// The judge's state: its verdicts, and the folders being judged or that failed lately.
pub(crate) struct Judge {
    pub verdicts: Verdicts,
    tried: Mutex<HashMap<PathBuf, Tried>>,
    /// Held while rules are added or taken back: two gestures on one file never lose a write.
    pub(super) writing: Mutex<()>,
}

impl Judge {
    pub(crate) fn new(data: &std::path::Path) -> Judge {
        Judge {
            verdicts: Verdicts::new(data),
            tried: Mutex::new(HashMap::new()),
            writing: Mutex::new(()),
        }
    }

    /// Whether `p` may be judged now: no judgment of its folder at work, and none of the same
    /// rules failed within `AGAIN`. Marks it at work.
    fn claim(&self, p: &Pending) -> bool {
        let print = print_of(&p.to_judge);
        let mut tried = self.tried.lock();
        if let Some(t) = tried.get(&p.folder)
            && (t.working || (t.print == print && t.at.elapsed() < AGAIN))
        {
            return false;
        }
        let t = Tried {
            at: Instant::now(),
            print,
            working: true,
        };
        // Owned: the folder is the key past this call.
        tried.insert(p.folder.clone(), t);
        true
    }

    /// The judgment of `folder` ended: done, it is forgotten; failed, it waits `AGAIN`.
    fn done(&self, folder: &std::path::Path, judged: bool) {
        let mut tried = self.tried.lock();
        match judged {
            true => {
                tried.remove(folder);
            }
            false => {
                if let Some(t) = tried.get_mut(folder) {
                    t.at = Instant::now();
                    t.working = false;
                }
            }
        }
    }
}

/// The judge's request: the shared file, then the rules, numbered from 1.
fn request(shared: &str, rules: &[ToolRule]) -> String {
    use std::fmt::Write as _;
    // Allocated: the request's text, once per judgment; `write!` to a String never fails.
    let mut out = format!(
        "<instruction-file>\n{}\n</instruction-file>\n\n<rules>\n",
        shared.trim()
    );
    for (k, r) in rules.iter().enumerate() {
        let _ = write!(out, "{}. {}\n{}\n\n", k + 1, r.heading(), r.text.trim());
    }
    out.push_str("</rules>");
    out
}

/// The numbers a reply names, of `n` rules (from 1): a reply of numbers and commas alone, or
/// `none`; None for any other (unreadable: judged again later; "2 is said, 1 is not" names no
/// verdict).
fn missing(reply: &str, n: usize) -> Option<Vec<usize>> {
    let reply = reply.trim().trim_end_matches('.');
    if reply.eq_ignore_ascii_case("none") {
        return Some(Vec::new());
    }
    if reply.is_empty()
        || !reply
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c.is_whitespace())
    {
        return None;
    }
    // Allocated: the numbers named, a few.
    let mut named: Vec<usize> = reply
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|w| w.parse().ok())
        .filter(|k| (1..=n).contains(k))
        .collect();
    named.sort_unstable();
    named.dedup();
    Some(named)
}

/// The end of a folder's judgment, whatever ends it (a panic too): the folder is free again.
struct Ending {
    inner: Arc<Inner>,
    folder: PathBuf,
    judged: bool,
}

impl Drop for Ending {
    fn drop(&mut self) {
        self.inner.tool_rules.done(&self.folder, self.judged);
    }
}

impl Inner {
    /// The judges for conversation `id`, preferred first: the light model of its connector, then
    /// the other connectors' (on a server of this machine, its own model alone: nothing of it
    /// leaves the machine), those at their limit aside. Chosen by the tier each catalog declares.
    fn rule_judges(&self, id: &str) -> Vec<Pick> {
        let own = self.pick_of(id).map(|p| {
            let p = crate::redirect::resolve_inner(self, &p).unwrap_or(p);
            Pick { speed: None, ..p }
        });
        if self.on_machine(id) {
            return own.into_iter().collect();
        }
        // Owned: the connectors' ids, out of the settings' lock before each is asked.
        let ids: Vec<String> = self
            .config
            .read()
            .connectors
            .iter()
            .map(|c| c.id.clone())
            .collect();
        let first = own.as_ref().map(|p| p.connector.as_str());
        // Allocated: the judges in their order, a few.
        let mut picks: Vec<Pick> = Vec::new();
        for c in first
            .into_iter()
            .chain(ids.iter().map(String::as_str).filter(|c| Some(*c) != first))
        {
            if let Some(p) = self.tier_pick(c, Tier::Light) {
                let p = crate::redirect::resolve_inner(self, &p).unwrap_or(p);
                if self.usable_for(&p)
                    && !picks
                        .iter()
                        .any(|q| q.connector == p.connector && q.model == p.model)
                {
                    picks.push(p);
                }
            }
        }
        picks
    }

    /// Judges each of `pending` (conversation `id`'s folders) in the background, those already
    /// at work or failed lately aside; what it finds is kept for the next look.
    pub(crate) fn judge_rules(self: &Arc<Self>, id: &str, pending: Vec<Pending>) {
        for p in pending {
            if p.to_judge.is_empty() || !self.tool_rules.claim(&p) {
                continue;
            }
            // Shared with the judgment, which outlives this call; the id and the folder copied for
            // it (the folder marks the judgment's end, whatever comes of its write).
            let (inner, id) = (Arc::clone(self), id.to_string());
            let ending = Ending {
                inner: Arc::clone(self),
                folder: p.folder.clone(),
                judged: false,
            };
            self.rt.spawn(async move {
                // Moved whole into the task (a field alone would be captured): it ends with it.
                let mut ending = ending;
                let Some(judged) = inner.judge(&id, &p).await else {
                    return;
                };
                // The verdicts written off the async threads; the interfaces look again.
                let keeping = Arc::clone(&inner);
                let kept = tokio::task::spawn_blocking(move || {
                    keeping
                        .tool_rules
                        .verdicts
                        .keep(&p.folder, &p.shared, &p.held, &judged)
                })
                .await;
                ending.judged = kept.is_ok();
                inner.emit(crate::EngineEvent::RulesJudged);
            });
        }
    }

    /// One folder's rules judged by the first judge that answers: each rule, and whether the
    /// shared file does not say it; None: none answered with a verdict.
    async fn judge(self: &Arc<Self>, id: &str, p: &Pending) -> Option<Vec<(ToolRule, bool)>> {
        let system: Arc<str> = Arc::from(SYSTEM);
        let text = request(&p.shared, &p.to_judge);
        for pick in self.rule_judges(id) {
            let ask = Ask {
                pick,
                system: Arc::clone(&system),
                // Owned: the call keeps its request (the same for each judge asked).
                blocks: vec![Block::new(text.clone(), false)],
                imgs: Vec::new(),
                tools: None,
                // Nobody waits on it: a summary's lane.
                foreground: false,
            };
            // A judge that does not answer (an outage, a limit, a refusal): the next one.
            let Ok(reply) = ask_once(self, ask, Some(id), None, &|_| {}).await else {
                continue;
            };
            let Some(named) = missing(&reply, p.to_judge.len()) else {
                continue;
            };
            // Cloned: the verdicts keep the rules they speak of past the request.
            return Some(
                p.to_judge
                    .iter()
                    .enumerate()
                    .map(|(k, r)| (r.clone(), named.contains(&(k + 1))))
                    .collect(),
            );
        }
        None
    }
}
