//! Putting the version before back in place, so that it holds whatever stops it midway. A plan
//! is written whole before anything moves (`rolling`, beside the programs, held locked while it
//! runs: two launchers that fail at once take turns, the second finding nothing left to do);
//! each step can be done again; and no program's path is ever empty: the failed file is first
//! kept under a second name in the `failed-*` folder, then the one before comes in over it in one
//! rename. A launch that finds a plan not finished (the machine went down meanwhile) finishes it
//! before anything else.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{PREVIOUS, TRIAL_DIR, mark_of};

/// The plan of a rollback underway; empty once done (the file stays, at 0 bytes: it is the lock
/// the next rollback takes).
const JOURNAL: &str = "rolling";
/// Where a version that did not start goes (a new folder each time, removed by the next install).
const FAILED: &str = "failed";
/// How many times a step that a file's sharing refuses is tried (an antivirus, the shell reading
/// icons), and the pause between tries.
const TRIES: u32 = 5;
const PAUSE: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_millis(100)
};

/// How a rollback went.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Rollback {
    /// The version before is back; the failed one went to this folder.
    Done(PathBuf),
    /// Another launch had put it back already.
    AlreadyBack,
    /// Another launch of this program showed itself meanwhile: nothing is put back.
    Passed,
}

/// Whether a rollback is underway or was cut short.
pub(super) fn pending(dir: &Path) -> bool {
    std::fs::metadata(dir.join(JOURNAL)).is_ok_and(|m| m.len() > 0)
}

/// Finishes the rollback underway, once whoever runs it lets go: the folder the failed version
/// went to, None when nothing was left to do.
pub(super) fn finish_pending(dir: &Path) -> io::Result<Option<PathBuf>> {
    let mut held = Held::take(dir)?;
    let Some(plan) = held.plan()? else {
        return Ok(None);
    };
    finish(dir, &plan)?;
    held.done()?;
    Ok(Some(dir.join(&plan.failed)))
}

/// Puts the version before program `name` back in place, unless another launch did it or the
/// program showed itself meanwhile.
pub(super) fn roll_back(dir: &Path, name: &std::ffi::OsStr) -> io::Result<Rollback> {
    let mut held = Held::take(dir)?;
    let plan = match held.plan()? {
        // Another launcher's, or one cut short: the same version goes, finished here.
        Some(plan) => plan,
        None => {
            if !dir.join(PREVIOUS).join(name).is_file() {
                return Ok(Rollback::AlreadyBack);
            }
            if !mark_of(dir, name).is_file() {
                return Ok(Rollback::Passed);
            }
            let plan = Plan::of(dir)?;
            held.write(&plan)?;
            plan
        }
    };
    finish(dir, &plan)?;
    held.done()?;
    Ok(Rollback::Done(dir.join(&plan.failed)))
}

/// A step, done again a few times while the file's sharing refuses it (never for a file that is
/// not there: done by another, or nothing to do).
pub(super) fn again<T>(mut step: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut tries = 1;
    loop {
        match step() {
            Err(e) if e.kind() != io::ErrorKind::NotFound && tries < TRIES => {
                tries += 1;
                std::thread::sleep(PAUSE);
            }
            done => return done,
        }
    }
}

/// The journal, locked for as long as this is held.
struct Held(File);

impl Held {
    fn take(dir: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(JOURNAL))?;
        file.lock()?;
        Ok(Self(file))
    }

    /// The plan underway, if a whole one is written.
    fn plan(&mut self) -> io::Result<Option<Plan>> {
        // Owned: the plan's text, a few hundred bytes once per rollback.
        let mut text = String::new();
        self.0.seek(SeekFrom::Start(0))?;
        self.0.read_to_string(&mut text)?;
        Ok(Plan::read(&text))
    }

    /// Writes the plan, on the disk for good before anything moves.
    fn write(&mut self, plan: &Plan) -> io::Result<()> {
        self.0.set_len(0)?;
        self.0.seek(SeekFrom::Start(0))?;
        self.0.write_all(plan.text().as_bytes())?;
        self.0.sync_all()
    }

    fn done(&mut self) -> io::Result<()> {
        self.0.set_len(0)?;
        self.0.sync_all()
    }
}

/// What a rollback does.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    /// The folder the failed version goes to, by name.
    failed: String,
    /// The failed version's own files (the version before has none of that name): they leave.
    out: Vec<String>,
    /// The version before's files, libraries first and programs last: they come back.
    back: Vec<String>,
}

impl Plan {
    /// The plan for the install at `dir` as it is: only its programs and libraries move.
    fn of(dir: &Path) -> io::Result<Self> {
        let mut back = parts(&dir.join(PREVIOUS))?;
        let mut out = parts(dir)?;
        out.retain(|n| !back.iter().any(|b| b.eq_ignore_ascii_case(n)));
        back.sort_by(|a, b| (is_program(a), a).cmp(&(is_program(b), b)));
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Ok(Self {
            // Owned: the folder's name, kept in the plan.
            failed: format!("{FAILED}-{at}-{}", std::process::id()),
            out,
            back,
        })
    }

    /// One line each: the folder, the files, then `end` (a plan without it was never whole).
    fn text(&self) -> String {
        // Owned: the plan's text, written once.
        let mut text = format!("{}\n", self.failed);
        for name in &self.out {
            text.push_str("out ");
            text.push_str(name);
            text.push('\n');
        }
        for name in &self.back {
            text.push_str("back ");
            text.push_str(name);
            text.push('\n');
        }
        text.push_str("end\n");
        text
    }

    fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let failed = lines.next().filter(|f| f.starts_with(FAILED))?;
        // Owned: the plan, read once.
        let (mut out, mut back) = (Vec::new(), Vec::new());
        for line in lines {
            if line == "end" {
                return Some(Self {
                    failed: failed.to_string(),
                    out,
                    back,
                });
            }
            match line.split_once(' ') {
                Some(("out", name)) => out.push(name.to_string()),
                Some(("back", name)) => back.push(name.to_string()),
                _ => return None,
            }
        }
        None
    }
}

/// The programs and libraries of a folder, by name (what an install puts there; the other files
/// stay where they are).
fn parts(dir: &Path) -> io::Result<Vec<String>> {
    // Owned: the names, a dozen at most, once per rollback.
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        if let Ok(name) = entry.file_name().into_string()
            && (is_program(&name) || ends_with(&name, ".dll"))
        {
            names.push(name);
        }
    }
    Ok(names)
}

fn is_program(name: &str) -> bool {
    ends_with(name, ".exe")
}

fn ends_with(name: &str, suffix: &str) -> bool {
    name.len() >= suffix.len()
        && name.as_bytes()[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
}

/// Does what is left of the plan: what was done already is passed over.
fn finish(dir: &Path, plan: &Plan) -> io::Result<()> {
    let failed = dir.join(&plan.failed);
    std::fs::create_dir_all(&failed)?;
    for name in &plan.out {
        match again(|| std::fs::rename(dir.join(name), failed.join(name))) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    let previous = dir.join(PREVIOUS);
    for name in &plan.back {
        let (source, target) = (previous.join(name), dir.join(name));
        if !source.is_file() {
            continue;
        }
        // The failed file, kept for a look under a second name; a copy that fails loses nothing
        // of the install.
        let kept = failed.join(name);
        if target.is_file() && !kept.exists() && std::fs::hard_link(&target, &kept).is_err() {
            let _ = std::fs::copy(&target, &kept);
        }
        if again(|| std::fs::rename(&source, &target)).is_ok() {
            continue;
        }
        // In use (another program of the failed version runs, or holds the library): it can be
        // renamed, not replaced. Moved aside, then the one before comes in, an instant later.
        if target.exists() {
            // Owned: the name aside, once per file in use.
            let aside = failed.join(format!("{name}.in-use"));
            again(|| std::fs::rename(&target, &aside))?;
        }
        again(|| std::fs::rename(&source, &target))?;
    }
    let _ = std::fs::remove_dir(&previous);
    let _ = std::fs::remove_dir_all(dir.join(TRIAL_DIR));
    Ok(())
}
