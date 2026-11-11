//! What each conversation was in the middle of, kept in `<data>/waits.json` so that the next
//! engine goes on as this one would have (AGENTS.md §3: nothing typed is lost, every wait
//! repairs itself): messages logged and waiting for their answer (a usage limit, an outage,
//! behind a turn), and whether a call was under way (`cut`), which the next engine resumes
//! (`chat::resume`), with the approvals its coding agent waited on the user for, which the next
//! engine asks again instead (`asked`). Written when the engine lets its data folder go, and while
//! turns run, so a crash leaves it too. The file exists only while something waits or runs: a few
//! bytes per conversation, gone once the next engine takes them.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use alpaa_core::Approval;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::Inner;
use crate::saver::Saver;

/// Pages `[id, end)` logged as one message (`chat::Range`).
type Range = (u64, u64);

/// What a conversation left: its messages waiting, whether a call was under way, and the
/// approvals that call waited on.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Left {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wait: Vec<Range>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
    /// Without their input: no front end shows it, and it may hold a whole file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked: Vec<Approval>,
}

pub(crate) struct Waits {
    path: PathBuf,
    map: Mutex<BTreeMap<String, Left>>,
    /// How many of each conversation's messages on their way (`Meta::sending`, the first ones)
    /// an earlier run left: those its journal may hold already, settled once it opens.
    sending: Mutex<HashMap<String, usize>>,
}

impl Waits {
    /// What an earlier engine left (a small file, read at start like the settings).
    pub(crate) fn load(data: &Path) -> Waits {
        let path = data.join("waits.json");
        // Absent: nothing waits. Unreadable (a torn write): said, and nothing is resumed.
        let map = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                tracing::error!("{}: {e}", path.display());
                BTreeMap::new()
            }),
            Err(_) => BTreeMap::new(),
        };
        Waits {
            path,
            map: Mutex::new(map),
            sending: Mutex::new(HashMap::new()),
        }
    }

    /// `n` messages of `id` were on their way when an earlier run stopped (read at start).
    pub(crate) fn sending_left(&self, id: &str, n: usize) {
        // Owned: kept until the conversation opens.
        self.sending.lock().insert(id.to_string(), n);
    }

    /// How many messages on their way to `id` an earlier run left, taken: settled now.
    pub(crate) fn take_sending(&self, id: &str) -> usize {
        self.sending.lock().remove(id).unwrap_or(0)
    }

    /// The conversations that left something.
    pub(crate) fn ids(&self) -> Vec<String> {
        // Allocated: the ids outlive the lock, each one opened on its own task.
        self.map.lock().keys().cloned().collect()
    }

    /// What `id` left, taken: its engine goes on with it from now on. Nothing once that engine
    /// lets the folder go (`leaving`, checked under the same lock `keep` takes): it stays for
    /// the next one.
    pub(crate) fn take(
        &self,
        id: &str,
        saver: &Arc<Saver>,
        leaving: impl FnOnce() -> bool,
    ) -> Left {
        let mut map = self.map.lock();
        if leaving() {
            return Left::default();
        }
        let Some(taken) = map.remove(id) else {
            return Left::default();
        };
        self.write(&map, saver);
        taken
    }

    /// A call of `id` is under way: a crash from now on leaves it cut, for the next engine to
    /// resume.
    pub(crate) fn fly(&self, id: &str, saver: &Arc<Saver>) {
        let mut map = self.map.lock();
        match map.get_mut(id) {
            Some(left) if left.cut => return,
            Some(left) => left.cut = true,
            None => {
                // Owned: kept until the turns end.
                map.insert(
                    id.to_string(),
                    Left {
                        cut: true,
                        ..Left::default()
                    },
                );
            }
        }
        self.write(&map, saver);
    }

    /// The call under way of `id` waits on the user for `approval`: a crash from now on leaves
    /// it, for the next engine to ask again rather than resume (`resume::after_cut`).
    pub(crate) fn ask(&self, id: &str, approval: &Approval, saver: &Arc<Saver>) {
        let mut map = self.map.lock();
        // Owned: the id kept until the turns end, the approval until it is answered or gone.
        let left = map.entry(id.to_string()).or_default();
        left.cut = true;
        left.asked.retain(|a| a.id != approval.id);
        // Its words copied, not its input (it may hold a whole file, and no front end shows it).
        left.asked.push(Approval {
            id: approval.id.clone(),
            need: approval.need,
            tool: approval.tool.clone(),
            what: approval.what.clone(),
            why: approval.why.clone(),
            input: serde_json::Value::Null,
        });
        self.write(&map, saver);
    }

    /// Approval `approval` of `id` waits no more (answered, taken back, its call over).
    pub(crate) fn asked_gone(&self, id: &str, approval: &str, saver: &Arc<Saver>) {
        let mut map = self.map.lock();
        let Some(left) = map.get_mut(id) else {
            return;
        };
        let before = left.asked.len();
        left.asked.retain(|a| a.id != approval);
        if left.asked.len() != before {
            self.write(&map, saver);
        }
    }

    /// The messages of `id` waiting now, no call under way: as its turns start (a crash while
    /// they settle), and as they end not cut by the engine leaving (a usage limit can last
    /// hours).
    pub(crate) fn waiting(&self, id: &str, wait: &[Range], saver: &Arc<Saver>) {
        let mut map = self.map.lock();
        // Compared first: most turns change nothing here, and nothing is allocated then.
        let same = match map.get(id) {
            Some(was) => !was.cut && was.wait == wait,
            None => wait.is_empty(),
        };
        if same {
            return;
        }
        if wait.is_empty() {
            map.remove(id);
        } else {
            // Owned: a few ranges, kept until the next change.
            let now = Left {
                wait: wait.to_vec(),
                ..Left::default()
            };
            map.insert(id.to_string(), now);
        }
        self.write(&map, saver);
    }

    /// The messages still waiting in each conversation, as the engine lets the folder go; a
    /// call cut on the way stays cut.
    pub(crate) fn keep(&self, left: Vec<(String, Vec<Range>)>, saver: &Arc<Saver>) {
        let mut map = self.map.lock();
        let mut changed = false;
        for (id, ranges) in left {
            if ranges.is_empty() {
                continue;
            }
            map.entry(id).or_default().wait = ranges;
            changed = true;
        }
        if changed {
            self.write(&map, saver);
        }
    }

    fn write(&self, map: &BTreeMap<String, Left>, saver: &Arc<Saver>) {
        if map.is_empty() {
            saver.remove(self.path.clone());
            return;
        }
        match serde_json::to_vec(map) {
            Ok(bytes) => saver.put(self.path.clone(), bytes),
            Err(e) => tracing::error!("waits: {e}"),
        }
    }
}

/// An approval kept in the file while it waits on the user (`Waits::ask`): gone with its wait,
/// unless the engine lets the folder go, which leaves it for the next one.
pub(crate) struct Asked {
    inner: Weak<Inner>,
    id: String,
    approval: String,
}

impl Asked {
    pub(crate) fn new(inner: &Arc<Inner>, id: &str, approval: &Approval) -> Asked {
        inner.waits.ask(id, approval, &inner.saver);
        Asked {
            inner: Arc::downgrade(inner),
            // Owned: the guard outlives the request it names.
            id: id.to_string(),
            approval: approval.id.clone(),
        }
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade()
            && !inner.leaving()
        {
            inner
                .waits
                .asked_gone(&self.id, &self.approval, &inner.saver);
        }
    }
}
