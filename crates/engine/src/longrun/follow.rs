//! A command as a1pa follows it: a thread waits for what its keeper lets go of, and its
//! conversation is told once of each thing that comes of it.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::{Job, JobKind};

use super::keeper::{self, End};
use super::{Control, Ended, KEPT, Run, SOURCE, owner, prompt, read, remove, tail};
use crate::Inner;
use crate::conversations::{Mail, now_ms};

impl Inner {
    /// Waits, on a thread of its own, for the line asked about, for the command's end, then for the
    /// windows it leaves to close. `keeper`: started by this a1pa.
    pub(super) fn follow(
        self: &Arc<Self>,
        chat: &str,
        run: &Run,
        keeper: Option<alpaa_connectors::Apart>,
    ) {
        let dir = self.run_dir(&run.id);
        if let Some(ready) = read::<keeper::Ready>(&dir, keeper::READY) {
            alpaa_connectors::bench_held(chat, &ready.name);
            if let Some(desktop) = &ready.desktop {
                alpaa_connectors::bench::adopt(desktop);
            }
        }
        // Weak: a command never keeps an engine that ended. Owned: the thread's own.
        let (inner, id, watched) = (Arc::downgrade(self), run.id.clone(), run.watched);
        let ended = run.ended.is_some();
        // Each lock is let go at once: it only says that the keeper let go of it.
        let until_free = |lock: PathBuf| match keeper::lock(&lock) {
            // Its folder went: nothing is left to wait for.
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                tracing::warn!("{}: not waited for: {e}", lock.display());
                false
            }
            _ => true,
        };
        let waits = move || {
            if watched && until_free(dir.join(keeper::WATCH)) {
                let line = std::fs::read_to_string(dir.join(keeper::TOLD));
                if let (Ok(line), Some(inner)) = (line, inner.upgrade()) {
                    inner.run_said(&id, &line);
                }
            }
            if !ended {
                if !until_free(dir.join(keeper::ALIVE)) {
                    return;
                }
                if let Some(inner) = inner.upgrade() {
                    inner.run_ended(&id, &dir);
                }
            }
            if dir.join(keeper::WINDOWS).exists()
                && until_free(dir.join(keeper::WINDOWS))
                && let Some(inner) = inner.upgrade()
            {
                inner.windows_closed(&id, &dir);
            }
            if let Some(keeper) = keeper {
                keeper.reap();
            }
        };
        // A small stack: it waits, reads a few kilobytes and ends.
        let started = std::thread::Builder::new()
            .name("a1pa-background".into())
            .stack_size(256 << 10)
            .spawn(waits);
        if let Err(e) = started {
            tracing::warn!("a background command is not followed until the next start: {e}");
        }
    }

    /// Command `id` wrote the line it was asked about.
    pub(super) fn run_said(self: &Arc<Self>, id: &str, line: &str) {
        // The next engine tells it: the meta still says it is to come.
        if self.leaving() {
            return;
        }
        let chat = self.update_run(id, |m, k| {
            let run = &mut m.background[k];
            if std::mem::take(&mut run.watched) && !run.stopped {
                let text = prompt::said(run, line);
                m.mail.push(Mail::new(text));
            }
        });
        if let Some(chat) = chat {
            crate::subchats::mail::arm_quiet(self, &chat);
        }
    }

    /// Command `id`, of folder `dir`, ended: said to its agent, once, unless it was stopped.
    pub(super) fn run_ended(self: &Arc<Self>, id: &str, dir: &Path) {
        if self.leaving() {
            return;
        }
        let end: Option<End> = read(dir, keeper::END);
        let windows = end.as_ref().is_some_and(|e| e.windows);
        if !windows {
            let_go(dir);
        }
        let output = tail(dir, prompt::TAIL).unwrap_or_default();
        // Allocated: the few whose log goes, once per command ended.
        let mut old = Vec::new();
        let chat = self.update_run(id, |m, k| {
            let run = &mut m.background[k];
            if run.ended.is_some() {
                return;
            }
            run.ended = Some(match &end {
                Some(end) => Ended {
                    at: end.at,
                    code: end.code,
                    cut: false,
                    windows,
                },
                None => Ended {
                    at: now_ms(),
                    code: None,
                    cut: true,
                    windows: false,
                },
            });
            run.watched = false;
            if !run.stopped {
                let text = prompt::ended(run, end.as_ref(), &output, dir);
                m.mail.push(Mail::new(text));
            }
            // One whose windows stay is known by its folder.
            let done = |r: &Run| r.ended.is_some_and(|e| !e.windows);
            let ended = m.background.iter().filter(|r| done(r)).count();
            let mut over = ended.saturating_sub(KEPT);
            m.background.retain(|r| {
                let goes = over > 0 && done(r);
                if goes {
                    over -= 1;
                    // Owned: its folder goes past the list's lock.
                    old.push(r.id.clone());
                }
                !goes
            });
        });
        let Some(chat) = chat else {
            // Its conversation went for good.
            remove(dir);
            return;
        };
        self.tell_runs(&chat);
        crate::subchats::mail::arm_quiet(self, &chat);
        for id in old {
            remove(&self.run_dir(&id));
        }
        if !windows {
            self.tidied(&chat, dir);
        }
    }

    /// The last window command `id`, of folder `dir`, had opened closed.
    pub(super) fn windows_closed(self: &Arc<Self>, id: &str, dir: &Path) {
        let_go(dir);
        if self.leaving() {
            return;
        }
        let chat = self.update_run(id, |m, k| {
            if let Some(ended) = &mut m.background[k].ended {
                ended.windows = false;
            }
        });
        if let Some(chat) = chat {
            self.tidied(&chat, dir);
        }
    }

    /// What an ended command's folder says of it goes, once conversation `chat`'s meta says it on
    /// the disk: an a1pa that stops before finds it there again.
    pub(super) fn tidied(&self, chat: &str, dir: &Path) {
        if self.saved(chat).is_ok() && !self.leaving() {
            tidy(dir);
        }
    }

    /// The commands conversation `chat` runs, told to every interface (`jobs`).
    pub(crate) fn tell_runs(self: &Arc<Self>, chat: &str) {
        let jobs = {
            let convs = self.convs.lock();
            // Allocated: what the interfaces show, a few short strings a command.
            convs.get(chat).map_or_else(Vec::new, |m| {
                m.background
                    .iter()
                    .filter(|r| r.ended.is_none())
                    .filter(|r| owner(convs.iter(), &r.id).is_some_and(|o| o.id == m.id))
                    .map(|r| Job {
                        id: r.id.clone(),
                        kind: JobKind::Command,
                        what: r.what.clone(),
                        since: r.since,
                        agent: None,
                    })
                    .collect()
            })
        };
        // Shared: the background work keeps it as long as it shows these commands.
        self.jobs_told(chat, SOURCE, jobs, Arc::new(Control(Arc::downgrade(self))));
    }
}

/// The windows of the command of folder `dir` are no conversation's on the bench any more.
fn let_go(dir: &Path) {
    if let Some(ready) = read::<keeper::Ready>(dir, keeper::READY) {
        alpaa_connectors::bench_let_go(&ready.name);
    }
}

/// An ended command keeps its log alone.
fn tidy(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        if ![keeper::LOG, keeper::FIRST, keeper::BEFORE]
            .iter()
            .any(|l| name == **l)
        {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
