//! The skills a coding agent gets, by its CLI's own mechanism (docs/CONNECTORS.md §6.12): a
//! folder of a1pa's, in its data folder, holding the skills not absent for the conversation as
//! a plugin Claude Code loads for the call (`--plugin-dir`, named `a1pa`, its skills under
//! `skills/<name>/SKILL.md`) and a skills root Codex's app server takes (`skills/extraRoots/set`).
//! A skill of the user's own comes with the files beside its `SKILL.md` (scripts, references),
//! copied. Nothing is written in the user's files nor in the project. Each set of skills has a
//! folder of its own, named by what it holds: written once, then shared by every call that has
//! the same.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::{Condvar, Mutex};

/// Active startup `prune` count: `materialize` waits until startup pruning completes so an
/// expired content-addressed folder is never reused and then deleted out from under an agent.
static PRUNING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

struct PruneGuard;

impl PruneGuard {
    fn enter() -> Self {
        *PRUNING.0.lock() += 1;
        Self
    }
}

impl Drop for PruneGuard {
    fn drop(&mut self) {
        let mut active = PRUNING.0.lock();
        *active = active.saturating_sub(1);
        if *active == 0 {
            PRUNING.1.notify_all();
        }
    }
}

fn wait_for_prune() {
    let mut active = PRUNING.0.lock();
    while *active > 0 {
        PRUNING.1.wait(&mut active);
    }
}

use sha2::{Digest, Sha256};

use super::Skill;

/// The plugin's name: what the agent sees before each skill's (`a1pa:rust`).
const PLUGIN: &str = "a1pa";

/// Written last in a set's folder: a folder without it is not whole, and is written again.
const WHOLE: &str = ".whole";

/// The files beside a skill's `SKILL.md` that go with it, at most: how many, and their bytes.
const SIDE_FILES: usize = 200;
const SIDE_BYTES: u64 = 8 << 20;

/// How deep the files beside a skill's `SKILL.md` are looked for.
const SIDE_DEPTH: usize = 8;

/// A skill an agent gets. Copied: two borrows and a flag.
#[derive(Clone, Copy, Debug)]
pub struct Given<'a> {
    pub skill: &'a Skill,
    /// It goes whatever the folders hold (the user's mode, not its conditions): the `paths` of
    /// its header are taken out of what the agent reads, so no agent holds it back by them.
    pub unbound: bool,
}

impl Given<'_> {
    /// Its `SKILL.md` as the agent reads it.
    fn text(&self) -> Cow<'_, str> {
        match self.unbound {
            true => super::head::without_paths(&self.skill.text),
            false => Cow::Borrowed(&self.skill.text),
        }
    }
}

/// A file beside a skill's `SKILL.md`.
struct Side {
    /// Its path from the skill's folder, with `/` between parts.
    rel: String,
    path: PathBuf,
    len: u64,
    /// When it was last written, in nanoseconds: a file changed in place makes a new set.
    modified: u128,
}

/// The files beside the `SKILL.md` in `dir`, within the bounds (more are left out, said in the
/// log). Links are not followed: a skill's files are its own.
fn sides(dir: &Path) -> Vec<Side> {
    // Allocated: the files found and the folders left to look in, a few, once per call.
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new(), 0usize)];
    let mut bytes = 0u64;
    while let Some((at, rel_at, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let name = e.file_name();
            let name = name.to_string_lossy();
            // Hidden entries (a clone's `.git`, a system's notes) are not the skill's.
            if name.starts_with('.') {
                continue;
            }
            // Allocated: the entry's path from the skill's folder.
            let rel = match rel_at.is_empty() {
                true => name.to_string(),
                false => format!("{rel_at}/{name}"),
            };
            if kind.is_dir() && depth < SIDE_DEPTH {
                stack.push((e.path(), rel, depth + 1));
            } else if kind.is_file() && rel != "SKILL.md" {
                let Ok(meta) = e.metadata() else { continue };
                if out.len() >= SIDE_FILES || bytes + meta.len() > SIDE_BYTES {
                    tracing::warn!(
                        "skill {}: {rel} left out (too many or too large)",
                        dir.display()
                    );
                    continue;
                }
                bytes += meta.len();
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                out.push(Side {
                    rel,
                    path: e.path(),
                    len: meta.len(),
                    modified,
                });
            }
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

/// The folder `skills` are written in under `data`: named by what they hold (the first 16 bytes
/// of a SHA-256 of their names, texts and side files, the same from one build to the next).
fn folder_of(data: &Path, skills: &[(Given, Vec<Side>)]) -> PathBuf {
    let mut h = Sha256::new();
    for (g, sides) in skills {
        h.update(g.skill.name.as_bytes());
        h.update([0]);
        h.update(g.text().as_bytes());
        h.update([0]);
        for s in sides {
            h.update(s.rel.as_bytes());
            h.update(s.len.to_le_bytes());
            h.update(s.modified.to_le_bytes());
            h.update([0]);
        }
    }
    let digest = h.finalize();
    // Allocated: the folder's name, 32 hex digits, once per call of a coding agent.
    let name: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
    data.join("skills").join(name).join(PLUGIN)
}

/// Whether a skill's name is one both CLIs read and a folder can take: lower-case letters,
/// digits and `-`, at most 64, never a name Windows keeps for a device. Another one is left out of the agent's folder (said in the log), never
/// written anywhere else.
pub fn valid_name(name: &str) -> bool {
    // Names Windows keeps for its devices, which no folder can take.
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
    let device = DEVICES.contains(&name)
        || ((name.starts_with("com") || name.starts_with("lpt"))
            && name.len() == 4
            && name.as_bytes()[3].is_ascii_digit());
    !name.is_empty()
        && name.len() <= 64
        && !device
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The plugin folder holding `skills` under `data`, written if it is not there whole yet; None
/// if it could not be (the call goes without them, said in the log). Its `skills` folder is
/// the root Codex takes. Each writer writes beside, in a folder of its own, then renames it into
/// place: two calls of the same set never mix their files, and a set whose folder is not whole
/// (an earlier write cut short) is written again.
pub fn materialize(data: &Path, skills: &[Given]) -> Option<PathBuf> {
    wait_for_prune();
    // Allocated: the skills the agent can read, by a name both CLIs take, each with its side
    // files, once per call.
    let skills: Vec<(Given, Vec<Side>)> = skills
        .iter()
        .filter(|g| {
            let ok = valid_name(&g.skill.name);
            if !ok {
                tracing::warn!(
                    "skill {:?}: a name with other characters is left out",
                    g.skill.name
                );
            }
            ok
        })
        .map(|g| (*g, g.skill.dir.as_deref().map(sides).unwrap_or_default()))
        .collect();
    if skills.is_empty() {
        return None;
    }
    let root = folder_of(data, &skills);
    let set = root.parent()?;
    if set.join(WHOLE).is_file() {
        return Some(root);
    }
    /// Each writer's own folder beside the set: this process and a count.
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let n = WRITES.fetch_add(1, Ordering::Relaxed);
    // Allocated: the writer's folder, once per set written.
    let tmp = set.with_extension(format!("{}-{n}.part", std::process::id()));
    let write = || -> std::io::Result<()> {
        for (g, sides) in &skills {
            let dir = tmp.join(PLUGIN).join("skills").join(&g.skill.name);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("SKILL.md"), g.text().as_bytes())?;
            for s in sides {
                let to = dir.join(&s.rel);
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(&s.path, to)?;
            }
        }
        std::fs::write(tmp.join(WHOLE), b"")?;
        // A set left without its mark (a write cut short) gives way to this one.
        if set.exists() && !set.join(WHOLE).is_file() {
            let _ = std::fs::remove_dir_all(set);
        }
        std::fs::rename(&tmp, set)
    };
    let done = write();
    let _ = std::fs::remove_dir_all(&tmp);
    match done {
        Ok(()) => Some(root),
        // Another call wrote it whole meanwhile: it is there.
        Err(_) if set.join(WHOLE).is_file() => Some(root),
        Err(e) => {
            tracing::warn!("skills {}: {e}", root.display());
            None
        }
    }
}

/// Schedules `prune` on `rt`'s blocking pool while blocking any concurrent `materialize` from
/// reusing an expired set before the prune completes.
pub fn prune_in_background(data: PathBuf, rt: &tokio::runtime::Handle) {
    let guard = PruneGuard::enter();
    rt.spawn_blocking(move || {
        let _guard = guard;
        prune(&data);
    });
}

/// Removes the sets of skills under `data` not written in the last hour: at the start, when no
/// agent of a1pa's runs (they end with it), so each set is written again on its first use.
pub fn prune(data: &Path) {
    let _guard = PruneGuard::enter();
    let Ok(entries) = std::fs::read_dir(data.join("skills")) else {
        return;
    };
    let hour = std::time::Duration::from_secs(3600);
    for e in entries.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > hour);
        if old && let Err(err) = std::fs::remove_dir_all(e.path()) {
            tracing::debug!("skills {}: {err}", e.path().display());
        }
    }
}
