//! Which program runs for `git`, and what it gets in its environment.
//!
//! Under Windows, the `git` of Git for Windows that a PATH finds is a launcher (`<root>\cmd\
//! git.exe`): it sets a few variables, puts Git's own folders in front of the PATH, then starts
//! `<root>\mingw64\bin\git.exe`, which costs a process of its own (some 40 ms a call against 27
//! here). a1pa starts that `git.exe` itself, with the variables the launcher sets (`HOME` when
//! unset, its folders and the user's `bin` in front of the PATH, `MSYS`, `MSYSTEM`,
//! `PLINK_PROTOCOL`): what git and everything it starts (SSH, a credential helper, a hook) find
//! is the same, checked variable by variable on Git for Windows 2.45, the user's, found on the
//! PATH. Only that one: a git set by `set_program` (one found off the PATH, the copy a1pa
//! installs) runs through its launcher. At the least doubt (a launcher of another shape, a
//! 32-bit or ARM layout beside it, `MSYS` or `MSYSTEM` already set by whoever started a1pa), the
//! launcher runs as before. The PATH and the home are read once, when the runner is made: a1pa
//! never changes them while it runs. (On macOS and Linux, the login shell's variables are laid
//! over them in each run: `run::set_env`.)

use std::ffi::OsString;
#[cfg(windows)]
use std::path::Path;
use std::path::PathBuf;

/// The program for `git`, and the variables it gets on top of the app's own.
#[derive(Debug)]
pub(crate) struct Runner {
    pub exe: PathBuf,
    pub env: Vec<(&'static str, OsString)>,
}

impl Runner {
    /// `program` run as it is.
    fn plain(program: PathBuf) -> Runner {
        Runner {
            exe: program,
            env: Vec::new(),
        }
    }
}

/// What runs for `program`, or for the `git` on the PATH when None.
pub(crate) fn runner(program: Option<PathBuf>) -> Runner {
    #[cfg(windows)]
    {
        match (program, on_path("git.exe")) {
            // Set by whoever found it: run as it is (see above).
            (Some(program), _) => Runner::plain(program),
            (None, Some(launcher)) => direct(&launcher, |k| std::env::var_os(k))
                .unwrap_or_else(|| Runner::plain(launcher)),
            (None, None) => Runner::plain(PathBuf::from("git")),
        }
    }
    #[cfg(not(windows))]
    {
        Runner::plain(program.unwrap_or_else(|| PathBuf::from("git")))
    }
}

/// The first `name` a PATH holds.
#[cfg(windows)]
fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// `git.exe` of Git for Windows started as its launcher `launcher` would start it, given the
/// app's variables (`var`); None where that is not sure to be the same.
#[cfg(windows)]
pub(crate) fn direct(launcher: &Path, var: impl Fn(&str) -> Option<OsString>) -> Option<Runner> {
    let cmd = launcher.parent()?;
    let named = |p: &Path, n: &str| p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(n));
    if !named(launcher, "git.exe") || !named(cmd, "cmd") {
        return None;
    }
    let root = cmd.parent()?;
    let exe = root.join("mingw64").join("bin").join("git.exe");
    // Set by whoever started a1pa (a Git Bash): the launcher may keep or add to them. Another
    // layout beside it (32-bit, ARM): not the one checked.
    let other = ["mingw32", "clangarm64", "clang64"]
        .iter()
        .any(|d| root.join(d).is_dir());
    if !exe.is_file() || other || var("MSYS").is_some() || var("MSYSTEM").is_some() {
        return None;
    }
    // The home the launcher gives git when none is set: HOMEDRIVE and HOMEPATH when that folder
    // exists (a domain's home share), else the profile; set for git as the launcher sets it.
    let set_home = var("HOME");
    let home = match &set_home {
        Some(h) => h.clone(),
        None => {
            let drive = var("HOMEDRIVE").zip(var("HOMEPATH")).map(|(d, p)| {
                // Owned: the two halves joined, made once.
                let mut h = d;
                h.push(p);
                h
            });
            match drive.filter(|h| Path::new(h).is_dir()) {
                Some(h) => h,
                None => var("USERPROFILE")?,
            }
        }
    };
    // Owned: the PATH it gets, made once: Git's folders, the user's own `bin`, then the app's.
    let mut path = OsString::new();
    for dir in [
        root.join("mingw64").join("bin"),
        root.join("usr").join("bin"),
        Path::new(&home).join("bin"),
    ] {
        path.push(dir);
        path.push(";");
    }
    path.push(var("PATH").unwrap_or_default());
    // Owned: the variables the launcher sets, kept for each command.
    let mut env = vec![
        ("PATH", path),
        ("MSYS", OsString::from("disable_pcon")),
        ("MSYSTEM", OsString::from("MINGW64")),
    ];
    if var("PLINK_PROTOCOL").is_none() {
        env.push(("PLINK_PROTOCOL", OsString::from("ssh")));
    }
    if set_home.is_none() {
        env.push(("HOME", home));
    }
    Some(Runner { exe, env })
}

// The launcher is Git for Windows', and its paths Windows paths.
#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// A launcher of Git for Windows gives way to the `git.exe` it starts, with the launcher's
    /// variables; another program, a folder without that `git.exe`, or `MSYSTEM` already set
    /// keep the launcher.
    #[test]
    fn a_launcher_gives_way_to_the_git_it_starts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let launcher = root.join("cmd").join("git.exe");
        let vars = |extra: Option<(&'static str, &'static str)>| {
            move |k: &str| -> Option<OsString> {
                match (k, extra) {
                    ("USERPROFILE", _) => Some("C:\\Users\\u".into()),
                    ("PATH", _) => Some("C:\\Windows".into()),
                    (k, Some((x, v))) if k == x => Some(v.into()),
                    _ => None,
                }
            }
        };
        assert!(direct(&launcher, vars(None)).is_none(), "no git.exe beside");
        std::fs::create_dir_all(root.join("mingw64").join("bin")).unwrap();
        std::fs::write(root.join("mingw64").join("bin").join("git.exe"), b"").unwrap();
        let r = direct(&launcher, vars(None)).unwrap();
        assert_eq!(r.exe, root.join("mingw64").join("bin").join("git.exe"));
        let get = |k: &str| r.env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
        let path = get("PATH").unwrap().into_string().unwrap();
        let mingw = root.join("mingw64").join("bin");
        assert!(path.starts_with(&format!("{};", mingw.display())), "{path}");
        assert!(path.ends_with(";C:\\Users\\u\\bin;C:\\Windows"), "{path}");
        assert_eq!(get("MSYSTEM"), Some("MINGW64".into()));
        assert_eq!(get("PLINK_PROTOCOL"), Some("ssh".into()));
        // No HOME of its own: the launcher's, the profile here (no home share).
        assert_eq!(get("HOME"), Some(r"C:\Users\u".into()));
        assert!(direct(&launcher, vars(Some(("MSYSTEM", "MSYS")))).is_none());
        assert!(direct(&root.join("bin").join("git.exe"), vars(None)).is_none());
        // A HOME of the app's own: kept, its `bin` in the PATH.
        let r = direct(&launcher, vars(Some(("HOME", r"D:\home")))).unwrap();
        let path = r.env.iter().find(|(n, _)| *n == "PATH").unwrap().1.clone();
        assert!(path.into_string().unwrap().contains(r";D:\home\bin;"));
        assert!(!r.env.iter().any(|(n, _)| *n == "HOME"));
        // A 32-bit or ARM layout beside it: the launcher.
        std::fs::create_dir_all(root.join("clangarm64")).unwrap();
        assert!(direct(&launcher, vars(None)).is_none());
    }
}
