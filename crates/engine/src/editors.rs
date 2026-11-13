//! The editors installed on this machine, and a folder or a file opened in one of them, at a line
//! when the editor takes one. Found by their command on the PATH (as the shell of the login
//! finds them, `alpaa_connectors::find_program`, once that shell was read), else, on macOS, by
//! their application bundle in `/Applications` or `~/Applications`, whose own command line is
//! started (`open -a` only when the bundle holds none), and on Windows where their installers put
//! them (Sublime Text and the JetBrains IDEs, which leave the PATH alone: `Program Files`, the
//! Toolbox's folders). Each project keeps the editor last chosen there (`ProjectState::editor`),
//! offered first; a project with no choice offers first the one chosen last elsewhere
//! (`default_choice`). The file manager is always there ("Open folder", "Show in folder").
//! Nothing is installed or configured: an editor is the user's.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// How an editor takes a line to open a file at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AtLine {
    /// `-g file:line` (VS Code and its kin).
    Goto,
    /// `file:line` (Zed, Sublime Text).
    Colon,
    /// `--line N file` (the JetBrains IDEs).
    Flag,
    /// `-l N file` (Xcode's `xed`).
    Xed,
}

/// The system a1pa runs on, as the editors are looked for there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

impl Os {
    /// This machine's.
    pub fn here() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

/// A folder Windows installers put programs under, where an editor off the PATH is looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    /// `Program Files`, and `Program Files (x86)`.
    ProgramFiles,
    /// `%LOCALAPPDATA%\Programs`: per-user installs (the JetBrains Toolbox's since its 2.0).
    Programs,
    /// `%LOCALAPPDATA%`: the JetBrains Toolbox's older layout.
    LocalAppData,
}

/// An editor a1pa knows how to open.
#[derive(Debug, PartialEq, Eq)]
pub struct Editor {
    /// Its name in `projects.json`, never changed.
    pub id: &'static str,
    /// Its name on screen.
    pub name: &'static str,
    /// Its commands on the PATH, the first found used.
    programs: &'static [&'static str],
    /// Its application bundles on macOS, and the command line they hold (from the bundle's
    /// root), for an install whose command is not on the PATH (a Dock launch has none).
    apps: &'static [&'static str],
    inside: Option<&'static str>,
    /// Where its installers put it on Windows, for an install that leaves the PATH alone: under
    /// which root, then the path, a `*` standing for one folder of any name (a version's).
    windows: &'static [(Root, &'static str)],
    at_line: AtLine,
    /// The only system it is offered on (Xcode: macOS, and only with its bundle).
    only: Option<Os>,
}

/// A JetBrains IDE: its launcher, `64` first (Windows' own launcher, not the batch file), found
/// off the PATH where its own installer and the Toolbox put it.
macro_rules! jetbrains {
    ($id:literal, $name:literal, [$first:literal $(, $p:literal)*], [$($app:literal),+], $inside:literal) => {
        Editor {
            id: $id,
            name: $name,
            programs: &[$first $(, $p)*],
            apps: &[$($app),+],
            inside: Some($inside),
            windows: &[
                (Root::ProgramFiles, concat!("JetBrains/*/bin/", $first, ".exe")),
                (Root::Programs, concat!("*/bin/", $first, ".exe")),
                (Root::LocalAppData, concat!("JetBrains/Toolbox/apps/*/*/*/bin/", $first, ".exe")),
            ],
            at_line: AtLine::Flag,
            only: None,
        }
    };
}

/// A VS Code of some name: the same command line, `-g file:line`.
macro_rules! code {
    ($id:literal, $name:literal, $program:literal, $app:literal) => {
        Editor {
            id: $id,
            name: $name,
            programs: &[$program],
            apps: &[$app],
            inside: Some(concat!("Contents/Resources/app/bin/", $program)),
            // Its installers put it on the PATH.
            windows: &[],
            at_line: AtLine::Goto,
            only: None,
        }
    };
}

/// The editors a1pa knows, in the order offered: the most common first.
pub const ALL: &[Editor] = &[
    code!("vscode", "VS Code", "code", "Visual Studio Code.app"),
    code!("cursor", "Cursor", "cursor", "Cursor.app"),
    code!("windsurf", "Windsurf", "windsurf", "Windsurf.app"),
    code!("vscodium", "VSCodium", "codium", "VSCodium.app"),
    code!(
        "insiders",
        "VS Code Insiders",
        "code-insiders",
        "Visual Studio Code - Insiders.app"
    ),
    code!("kiro", "Kiro", "kiro", "Kiro.app"),
    code!(
        "antigravity",
        "Antigravity",
        "antigravity",
        "Antigravity.app"
    ),
    code!("trae", "Trae", "trae", "Trae.app"),
    code!("positron", "Positron", "positron", "Positron.app"),
    Editor {
        id: "zed",
        name: "Zed",
        // `zeditor` first: Linux packages it so, and ZFS ships a daemon named `zed`.
        programs: &["zeditor", "zed"],
        apps: &["Zed.app"],
        inside: Some("Contents/MacOS/cli"),
        windows: &[],
        at_line: AtLine::Colon,
        only: None,
    },
    Editor {
        id: "sublime",
        name: "Sublime Text",
        programs: &["subl"],
        apps: &["Sublime Text.app"],
        inside: Some("Contents/SharedSupport/bin/subl"),
        // Its Windows installer leaves the PATH alone.
        windows: &[
            (Root::ProgramFiles, "Sublime Text/subl.exe"),
            (Root::ProgramFiles, "Sublime Text 4/subl.exe"),
            (Root::ProgramFiles, "Sublime Text 3/subl.exe"),
        ],
        at_line: AtLine::Colon,
        only: None,
    },
    jetbrains!(
        "idea",
        "IntelliJ IDEA",
        ["idea64", "idea"],
        [
            "IntelliJ IDEA.app",
            "IntelliJ IDEA CE.app",
            "IntelliJ IDEA Ultimate.app"
        ],
        "Contents/MacOS/idea"
    ),
    jetbrains!(
        "rustrover",
        "RustRover",
        ["rustrover64", "rustrover"],
        ["RustRover.app"],
        "Contents/MacOS/rustrover"
    ),
    jetbrains!(
        "pycharm",
        "PyCharm",
        ["pycharm64", "pycharm"],
        [
            "PyCharm.app",
            "PyCharm CE.app",
            "PyCharm Professional Edition.app"
        ],
        "Contents/MacOS/pycharm"
    ),
    jetbrains!(
        "webstorm",
        "WebStorm",
        ["webstorm64", "webstorm"],
        ["WebStorm.app"],
        "Contents/MacOS/webstorm"
    ),
    jetbrains!(
        "goland",
        "GoLand",
        ["goland64", "goland"],
        ["GoLand.app"],
        "Contents/MacOS/goland"
    ),
    jetbrains!(
        "clion",
        "CLion",
        ["clion64", "clion"],
        ["CLion.app"],
        "Contents/MacOS/clion"
    ),
    jetbrains!(
        "rider",
        "Rider",
        ["rider64", "rider"],
        ["Rider.app"],
        "Contents/MacOS/rider"
    ),
    jetbrains!(
        "phpstorm",
        "PhpStorm",
        ["phpstorm64", "phpstorm"],
        ["PhpStorm.app"],
        "Contents/MacOS/phpstorm"
    ),
    jetbrains!(
        "rubymine",
        "RubyMine",
        ["rubymine64", "rubymine"],
        ["RubyMine.app"],
        "Contents/MacOS/rubymine"
    ),
    Editor {
        id: "android-studio",
        name: "Android Studio",
        programs: &["studio64", "studio"],
        apps: &["Android Studio.app"],
        inside: Some("Contents/MacOS/studio"),
        // Its own installer, then the Toolbox's two layouts.
        windows: &[
            (
                Root::ProgramFiles,
                "Android/Android Studio/bin/studio64.exe",
            ),
            (Root::Programs, "*/bin/studio64.exe"),
            (
                Root::LocalAppData,
                "JetBrains/Toolbox/apps/*/*/*/bin/studio64.exe",
            ),
        ],
        at_line: AtLine::Flag,
        only: None,
    },
    Editor {
        id: "xcode",
        name: "Xcode",
        // macOS installs a `xed` stub without Xcode: only with Xcode's own bundle.
        programs: &[],
        apps: &["Xcode.app"],
        inside: Some("Contents/Developer/usr/bin/xed"),
        windows: &[],
        at_line: AtLine::Xed,
        only: Some(Os::Mac),
    },
];

/// The editor `id` names, if a1pa knows it.
pub fn named(id: &str) -> Option<&'static Editor> {
    ALL.iter().find(|e| e.id == id)
}

/// How an installed editor is started: its command line, or its application bundle (macOS).
/// Copied: each interface keeps the editors it found, and an opening takes its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    Program(PathBuf),
    App(PathBuf),
}

/// Where `found` looks: the machine's own places (`Engine::editors_installed`), or a test's.
pub struct Places<'a> {
    /// A command found on the PATH.
    pub find: &'a dyn Fn(&str) -> Option<PathBuf>,
    /// Whether a file or a bundle is there.
    pub exists: &'a dyn Fn(&Path) -> bool,
    /// The folders in a folder, for a `*` of a Windows path.
    pub folders: &'a dyn Fn(&Path) -> Vec<PathBuf>,
    /// Where macOS keeps application bundles.
    pub apps: &'a [PathBuf],
    /// Windows' roots, each with its folder (Program Files has two).
    pub roots: &'a [(Root, PathBuf)],
}

/// The editors installed on `os`, in `ALL`'s order, as `at` finds them: a command on the PATH,
/// else a bundle on macOS, else a Windows install where its installer puts it. A command found
/// in an `sbin` folder is a system daemon's (ZFS's `zed`), never an editor's.
pub fn found(os: Os, at: &Places) -> Vec<(&'static Editor, Start)> {
    let daemon = |p: &Path| {
        p.parent()
            .and_then(Path::file_name)
            .is_some_and(|d| d.to_string_lossy().ends_with("sbin"))
    };
    let bundle = |e: &Editor| -> Option<Start> {
        if os != Os::Mac {
            return None;
        }
        // Allocated: the paths looked at, a few per editor, once per look.
        let app = at
            .apps
            .iter()
            .flat_map(|dir| e.apps.iter().map(move |a| dir.join(a)))
            .find(|p| (at.exists)(p))?;
        Some(
            match e.inside.map(|i| app.join(i)).filter(|p| (at.exists)(p)) {
                Some(cli) => Start::Program(cli),
                None => Start::App(app),
            },
        )
    };
    let installed = |e: &Editor| -> Option<Start> {
        if os != Os::Windows {
            return None;
        }
        e.windows.iter().find_map(|(root, path)| {
            at.roots
                .iter()
                .filter(|(r, _)| r == root)
                .find_map(|(_, dir)| under(dir, path, at))
                .map(Start::Program)
        })
    };
    ALL.iter()
        .filter(|e| e.only.is_none_or(|o| o == os))
        .filter_map(|e| {
            let program = e
                .programs
                .iter()
                .find_map(|p| (at.find)(p).filter(|path| !daemon(path)))
                .map(Start::Program);
            program
                .or_else(|| bundle(e))
                .or_else(|| installed(e))
                .map(|s| (e, s))
        })
        // Allocated: the editors found, a few, once per look.
        .collect()
}

/// The file `path` names under `dir`, a `*` standing for any one folder; of several, the newest
/// version, by the numbers in its folder's name (`IntelliJ IDEA 2025.1` before `IntelliJ IDEA
/// Community Edition 2024.3`, build `233.11799.241` before `233.9802.16`).
fn under(dir: &Path, path: &str, at: &Places) -> Option<PathBuf> {
    let Some((part, rest)) = path.split_once('/') else {
        // Allocated: the file's path, once per look.
        let file = dir.join(path);
        return (at.exists)(&file).then_some(file);
    };
    if part != "*" {
        // Allocated: the folder's path, once per look.
        return under(&dir.join(part), rest, at);
    }
    // Allocated: the folders of one folder, the newest first, once per look.
    let mut folders = (at.folders)(dir);
    folders.sort_by_cached_key(|f| std::cmp::Reverse(version_of(f)));
    folders.iter().find_map(|f| under(f, rest, at))
}

/// The numbers in a folder's name, in order: what tells its versions apart.
fn version_of(folder: &Path) -> Vec<u64> {
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    name.split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        // Allocated: a few numbers per folder, once per look.
        .collect()
}

/// The editor a project with no choice of its own offers first: the one chosen last in this run
/// (`last`), else the one most projects chose (the first in `ALL`'s order among equals). None
/// when no project chose any.
pub fn default_choice<'a>(
    states: impl Iterator<Item = &'a crate::projects::ProjectState>,
    last: Option<&'a str>,
) -> Option<&'a str> {
    if last.is_some() {
        return last;
    }
    // Allocated: a count per editor chosen somewhere, a few, once per menu.
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for id in states.filter_map(|s| s.editor.as_deref()) {
        match counts.iter_mut().find(|(e, _)| *e == id) {
            Some((_, n)) => *n += 1,
            None => counts.push((id, 1)),
        }
    }
    let rank = |id: &str| ALL.iter().position(|e| e.id == id).unwrap_or(usize::MAX);
    counts
        .into_iter()
        .max_by(|(a, n), (b, m)| n.cmp(m).then(rank(b).cmp(&rank(a))))
        .map(|(id, _)| id)
}

/// The editors of `installed`, the one `chosen` (a project's) first, the others in their order.
pub fn ordered<'a>(
    installed: &'a [(&'static Editor, Start)],
    chosen: Option<&'a str>,
) -> impl Iterator<Item = &'static Editor> + 'a {
    let first = installed.iter().find(move |(e, _)| Some(e.id) == chosen);
    first
        .into_iter()
        .chain(installed.iter().filter(move |(e, _)| Some(e.id) != chosen))
        .map(|(e, _)| *e)
}

/// The arguments that open `target` in an editor taking a line as `at` says, at `line` when
/// given and the target is a file; `root` first (the window that has it open takes the file),
/// for the editors whose command line takes both.
fn args(at: AtLine, target: &Path, line: Option<u32>, root: Option<&Path>) -> Vec<OsString> {
    let path = target.as_os_str();
    // Allocated: a few arguments, once per opening.
    let mut out: Vec<OsString> = Vec::with_capacity(4);
    if let (Some(root), AtLine::Goto | AtLine::Colon) = (root, at) {
        out.push(root.as_os_str().to_os_string());
    }
    let at_line = |n: u32| {
        // Allocated: as above.
        let mut s = path.to_os_string();
        s.push(format!(":{n}"));
        s
    };
    match (at, line) {
        (_, None) => out.push(path.to_os_string()),
        (AtLine::Goto, Some(n)) => out.extend(["-g".into(), at_line(n)]),
        (AtLine::Colon, Some(n)) => out.push(at_line(n)),
        (AtLine::Flag, Some(n)) => out.extend(["--line".into(), n.to_string().into(), path.into()]),
        (AtLine::Xed, Some(n)) => out.extend(["-l".into(), n.to_string().into(), path.into()]),
    }
    out
}

/// How long an editor's launcher is watched for an early end with an error (a broken install,
/// a launcher that points at nothing): one still running then, or ended well, has started.
const EARLY: std::time::Duration = std::time::Duration::from_millis(1500);

/// `target` (a folder, or a file at `line`, in the repository `root`) opened in `editor`, as
/// `start` starts it, on the calling thread (it watches the launcher a moment); the system's
/// words, or the last line its launcher wrote, when it did not start or ended at once with an
/// error (empty: nothing was said).
pub fn open(
    editor: &Editor,
    start: &Start,
    target: &Path,
    line: Option<u32>,
    root: Option<&Path>,
) -> Result<(), String> {
    let mut cmd = match start {
        Start::Program(p) => {
            let mut cmd = std::process::Command::new(p);
            cmd.args(args(editor.at_line, target, line, root));
            cmd
        }
        // A bundle with no command line of its own takes no line: the file opens at its top.
        Start::App(app) => {
            let mut cmd = std::process::Command::new("open");
            cmd.arg("-a").arg(app).arg(target);
            cmd
        }
    };
    cmd.envs(alpaa_connectors::login_env().iter().map(|(k, v)| (k, v)))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: a `code.cmd` flashes no console.
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A group of its own: a Ctrl+C in the terminal that started a1pa leaves the editor be.
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| crate::words::system(&e))?;
    // Its error stream read beside (an editor that stays may hold it for hours): its last line.
    let said = child.stderr.take().map(|mut err| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // Allocated: what it wrote, kept until it ends.
            let mut all = Vec::new();
            let _ = std::io::Read::read_to_end(&mut err, &mut all);
            let _ = tx.send(all);
        });
        rx
    });
    let end = std::time::Instant::now() + EARLY;
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => break None,
        }
    };
    match ended {
        Some(status) if !status.success() => {
            let words = said
                .and_then(|rx| rx.recv_timeout(std::time::Duration::from_millis(200)).ok())
                .map(|all| last_line(&all))
                .unwrap_or_default();
            Err(words)
        }
        Some(_) => Ok(()),
        None => {
            // Waited for beside, so an editor's launcher that ends later leaves nothing behind.
            std::thread::spawn(move || child.wait());
            Ok(())
        }
    }
}

/// The last line with words of what a launcher wrote, plain.
fn last_line(all: &[u8]) -> String {
    let text = String::from_utf8_lossy(all);
    text.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(crate::words::plain)
        .unwrap_or_default()
}

impl crate::Engine {
    /// The editors installed on this machine (reads a few files: off the interface's thread),
    /// once the login shell's PATH is known; a scenario's or a script's are VS Code and Zed,
    /// whatever the machine has.
    pub fn editors_installed(&self) -> Vec<(&'static Editor, Start)> {
        installed(&self.inner)
    }

    /// File `target` opened at `line` in the editor project `key` goes by (the one it chose,
    /// else the one chosen most elsewhere, while installed), else with the system's app, off the
    /// caller's thread: a TEMP marker the user goes to (`unfinished`). Answers the editor's name
    /// and its words when it did not start (empty: it said none), None once something opened. A
    /// scenario or a script opens nothing of the machine's.
    pub fn open_at(
        &self,
        target: PathBuf,
        line: u32,
        key: Option<PathBuf>,
    ) -> impl Future<Output = Option<(String, String)>> + Send + use<> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // A scenario whose machine's editors are broken (`editor:broken`) runs the real opening
        // of its first editor on a program that is not there: the system's own words, for its
        // captures.
        // Only a scenario's: its editors are a fixed few, nothing of the machine's is read.
        let broken = self.inner.pretend.get().is_some_and(|m| m.editor_broken);
        let first = broken
            .then(|| installed(&self.inner).into_iter().next())
            .flatten();
        if let Some((editor, _)) = first {
            let missing = self.inner.paths.data.join("no-editor-here");
            let said = open(editor, &Start::Program(missing), &target, Some(line), None).err();
            // Owned: the editor's name goes with its words to the front end that says it.
            let _ = tx.send(said.map(|why| (editor.name.to_string(), why)));
        } else if self.opens_nothing() {
            tracing::info!("a scenario opens {} in no editor", target.display());
            let _ = tx.send(None);
        } else {
            // Shared with the opening, which outlives this call.
            let inner = std::sync::Arc::clone(&self.inner);
            self.inner.rt.spawn_blocking(move || {
                let found = installed(&inner);
                let projects = inner.projects.get();
                let has = |id: &str| found.iter().find(|(e, _)| e.id == id);
                let chosen = key
                    .as_deref()
                    .and_then(|k| projects.states.get(k))
                    .and_then(|s| s.editor.as_deref())
                    .and_then(has)
                    .or_else(|| default_choice(projects.states.values(), None).and_then(has));
                let said = match chosen {
                    // Owned: the editor's name goes with its words to the front end that says it.
                    Some((editor, start)) => {
                        open(editor, start, &target, Some(line), key.as_deref())
                            .err()
                            .map(|why| (editor.name.to_string(), why))
                    }
                    None => {
                        crate::agents::open_in_system(&target.to_string_lossy());
                        None
                    }
                };
                let _ = tx.send(said);
            });
        }
        // The runtime gone before it answered: nothing to say.
        async move { rx.await.ok().flatten() }
    }
}

/// The editors installed on this machine, as `Engine::editors_installed` says.
fn installed(inner: &crate::Inner) -> Vec<(&'static Editor, Start)> {
    if inner.pretend.get().is_some() || scripted() {
        return ["vscode", "zed"]
            .into_iter()
            .filter_map(named)
            // Allocated: the scenario's few, once per look.
            .map(|e| (e, Start::Program(PathBuf::from(e.programs[0]))))
            .collect();
    }
    // The PATH a Dock or a launcher gives misses the user's own folders: the login shell's
    // first (read at the start, a few seconds at most). Called off the runtime's threads,
    // so the wait holds none of its workers.
    inner.rt.block_on(crate::login_env::ready());
    // Allocated: where macOS keeps bundles, two paths, once per look.
    let mut apps = vec![PathBuf::from("/Applications")];
    apps.extend(directories::BaseDirs::new().map(|b| b.home_dir().join("Applications")));
    found(
        Os::here(),
        &Places {
            find: &alpaa_connectors::find_program,
            exists: &|p| p.exists(),
            folders: &|dir| {
                std::fs::read_dir(dir)
                    .map(|entries| {
                        entries
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| p.is_dir())
                            // Allocated: the folders of one folder, once per look.
                            .collect()
                    })
                    .unwrap_or_default()
            },
            apps: &apps,
            roots: &windows_roots(),
        },
    )
}

impl crate::Engine {
    /// `target` opened in `editor` as `start` starts it, off the caller's thread; a changed file
    /// (`changed_in`: its repository's root) at the first line it changes, read in 2 s at most
    /// (past them it opens at its top). Answers the system's words when the editor did not start
    /// (said under the composer), None once it did. A scenario or a script opens nothing of the
    /// machine's.
    pub fn open_in_editor(
        &self,
        editor: &'static Editor,
        start: Start,
        target: PathBuf,
        changed_in: Option<PathBuf>,
    ) -> impl Future<Output = Option<String>> + Send + use<> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // A scenario whose machine's editors are broken (`editor:broken`) runs the real opening
        // on a program that is not there: the system's own words, for its captures.
        let broken = self.inner.pretend.get().is_some_and(|m| m.editor_broken);
        if broken {
            let missing = self.inner.paths.data.join("no-editor-here");
            let said = open(editor, &Start::Program(missing), &target, None, None).err();
            let _ = tx.send(said);
        } else if self.inner.pretend.get().is_some() || scripted() {
            tracing::info!("a scenario opens {} in no editor", target.display());
            let _ = tx.send(None);
        } else {
            self.inner.rt.spawn(async move {
                let line = match &changed_in {
                    Some(root) => {
                        let read = alpaa_git::first_changed_line(root, &target);
                        tokio::time::timeout(std::time::Duration::from_secs(2), read)
                            .await
                            .ok()
                            .flatten()
                    }
                    None => None,
                };
                let opened = tokio::task::spawn_blocking(move || {
                    open(editor, &start, &target, line, changed_in.as_deref())
                })
                .await;
                let said = match opened {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => {
                        tracing::warn!("{} did not open: {e}", editor.name);
                        Some(e)
                    }
                    // The blocking task panicked: said with no words of the system's.
                    Err(_) => Some(String::new()),
                };
                let _ = tx.send(said);
            });
        }
        // The runtime gone before it answered: nothing to say.
        async move { rx.await.ok().flatten() }
    }
}

/// Where Windows installers put programs off the PATH: Program Files (both), the user's own
/// programs, and the local app data the JetBrains Toolbox's older layout used. None elsewhere.
fn windows_roots() -> Vec<(Root, PathBuf)> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    // Allocated: four paths at most, once per look.
    let mut roots = Vec::with_capacity(4);
    for name in ["ProgramFiles", "ProgramFiles(x86)"] {
        roots.extend(var(name).map(|p| (Root::ProgramFiles, p)));
    }
    if let Some(local) = var("LOCALAPPDATA") {
        roots.push((Root::Programs, local.join("Programs")));
        roots.push((Root::LocalAppData, local));
    }
    roots
}

impl crate::Engine {
    /// Whether a scenario, a script or a capture runs: nothing of the machine's opens (an
    /// editor, the system's app for a file).
    pub fn opens_nothing(&self) -> bool {
        self.inner.pretend.get().is_some() || scripted()
    }
}

/// A run driven by a script or taken for a capture: the machine's editors are never shown nor
/// started, its temporary folder never tidied (`scratch`).
pub(crate) fn scripted() -> bool {
    std::env::var_os("A1PA_SCRIPT").is_some() || std::env::var_os("A1PA_CAPTURE").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(found: Vec<(&'static Editor, Start)>) -> Vec<(&'static str, Start)> {
        found.into_iter().map(|(e, s)| (e.id, s)).collect()
    }

    /// Each system finds its own: a command on the PATH first, a daemon's `zed` never, and on
    /// macOS a bundle's own command line (`open -a` when it holds none), Xcode only there and
    /// only with its bundle.
    #[test]
    fn each_system_finds_the_editors_installed_there() {
        let on_path = |p: &str| match p {
            "code" => Some(PathBuf::from("/usr/bin/code")),
            "zed" => Some(PathBuf::from("/usr/sbin/zed")),
            "idea64" => Some(PathBuf::from("C:/JetBrains/bin/idea64.exe")),
            _ => None,
        };
        let apps = [
            PathBuf::from("/Applications"),
            PathBuf::from("/Users/a/Applications"),
        ];
        let there = |p: &Path| {
            let p = p.to_string_lossy().replace('\\', "/");
            [
                "/Users/a/Applications/Zed.app",
                "/Users/a/Applications/Zed.app/Contents/MacOS/cli",
                "/Applications/PyCharm CE.app",
                "/Applications/Xcode.app",
                "/Applications/Xcode.app/Contents/Developer/usr/bin/xed",
            ]
            .contains(&p.as_str())
        };
        let code = ("vscode", Start::Program("/usr/bin/code".into()));
        let idea = ("idea", Start::Program("C:/JetBrains/bin/idea64.exe".into()));
        let none = |_: &Path| Vec::new();
        let at = Places {
            find: &on_path,
            exists: &there,
            folders: &none,
            apps: &apps,
            roots: &[],
        };
        assert_eq!(
            ids(found(Os::Linux, &at)),
            vec![code.clone(), idea.clone()],
            "a daemon's zed is no editor, and bundles are macOS's"
        );
        let mac = ids(found(Os::Mac, &at));
        let mac: Vec<(&str, String)> = mac
            .into_iter()
            .map(|(id, s)| match s {
                Start::Program(p) => (
                    id,
                    format!("run {}", p.to_string_lossy().replace('\\', "/")),
                ),
                Start::App(p) => (
                    id,
                    format!("open {}", p.to_string_lossy().replace('\\', "/")),
                ),
            })
            .collect();
        assert_eq!(
            mac,
            vec![
                ("vscode", "run /usr/bin/code".into()),
                (
                    "zed",
                    "run /Users/a/Applications/Zed.app/Contents/MacOS/cli".into()
                ),
                ("idea", "run C:/JetBrains/bin/idea64.exe".into()),
                ("pycharm", "open /Applications/PyCharm CE.app".into()),
                (
                    "xcode",
                    "run /Applications/Xcode.app/Contents/Developer/usr/bin/xed".into()
                ),
            ]
        );
        assert_eq!(named("zed").map(|e| e.name), Some("Zed"));
        assert_eq!(named("nope"), None);
    }

    /// On Windows, Sublime Text and a JetBrains IDE off the PATH are found where their
    /// installers put them, the newest version of several; nothing is looked for there
    /// elsewhere.
    #[test]
    fn windows_finds_editors_their_installers_left_off_the_path() {
        let off_path = |_: &str| None;
        let files = [
            "C:/PF/Sublime Text/subl.exe",
            "C:/PF/JetBrains/IntelliJ IDEA 2024.3/bin/idea64.exe",
            "C:/PF/JetBrains/IntelliJ IDEA 2025.1/bin/idea64.exe",
            "C:/L/Programs/RustRover/bin/rustrover64.exe",
            "C:/L/JetBrains/Toolbox/apps/PyCharm-P/ch-0/251.1/bin/pycharm64.exe",
        ];
        let there = |p: &Path| files.contains(&p.to_string_lossy().replace('\\', "/").as_str());
        let folders = |dir: &Path| -> Vec<PathBuf> {
            let dir = dir.to_string_lossy().replace('\\', "/");
            let mut out: Vec<PathBuf> = files
                .iter()
                .filter_map(|f| f.strip_prefix(&format!("{dir}/")))
                .filter_map(|rest| rest.split_once('/').map(|(d, _)| format!("{dir}/{d}")))
                .map(PathBuf::from)
                .collect();
            out.dedup();
            out
        };
        let roots = [
            (Root::ProgramFiles, PathBuf::from("C:/PF")),
            (Root::Programs, PathBuf::from("C:/L/Programs")),
            (Root::LocalAppData, PathBuf::from("C:/L")),
        ];
        let at = Places {
            find: &off_path,
            exists: &there,
            folders: &folders,
            apps: &[],
            roots: &roots,
        };
        let seen: Vec<(&str, String)> = found(Os::Windows, &at)
            .into_iter()
            .map(|(e, s)| match s {
                Start::Program(p) => (e.id, p.to_string_lossy().replace('\\', "/")),
                Start::App(_) => (e.id, "app".into()),
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("sublime", "C:/PF/Sublime Text/subl.exe".to_string()),
                (
                    "idea",
                    "C:/PF/JetBrains/IntelliJ IDEA 2025.1/bin/idea64.exe".into()
                ),
                (
                    "rustrover",
                    "C:/L/Programs/RustRover/bin/rustrover64.exe".into()
                ),
                (
                    "pycharm",
                    "C:/L/JetBrains/Toolbox/apps/PyCharm-P/ch-0/251.1/bin/pycharm64.exe".into()
                ),
            ]
        );
        assert!(
            found(Os::Linux, &at).is_empty(),
            "Windows' places are Windows' own"
        );
    }

    /// A project with no choice offers first the editor chosen last in this run, else the one
    /// most projects chose, the first known among equals; none when no project chose any.
    #[test]
    fn a_project_with_no_choice_takes_the_one_chosen_elsewhere() {
        use crate::projects::ProjectState;
        let chose = |id: &str| ProjectState {
            editor: Some(id.into()),
            ..ProjectState::default()
        };
        let states = [
            chose("zed"),
            chose("cursor"),
            chose("zed"),
            ProjectState::default(),
        ];
        assert_eq!(default_choice(states.iter(), None), Some("zed"));
        assert_eq!(default_choice(states.iter(), Some("idea")), Some("idea"));
        let even = [chose("zed"), chose("cursor")];
        assert_eq!(default_choice(even.iter(), None), Some("cursor"));
        assert_eq!(default_choice([ProjectState::default()].iter(), None), None);
    }

    /// A project's editor comes first, the others after it in their order; none chosen, or one
    /// no longer installed, keeps the order.
    #[test]
    fn a_projects_editor_is_offered_first() {
        let installed: Vec<(&'static Editor, Start)> = ["vscode", "zed", "idea"]
            .into_iter()
            .filter_map(named)
            .map(|e| (e, Start::Program(e.id.into())))
            .collect();
        let order = |chosen| {
            ordered(&installed, chosen)
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(Some("idea")), ["idea", "vscode", "zed"]);
        assert_eq!(order(None), ["vscode", "zed", "idea"]);
        assert_eq!(order(Some("sublime")), ["vscode", "zed", "idea"]);
    }

    /// Each editor is asked for a line its own way, the repository first for those whose window
    /// takes it; a folder, or no line, is the path alone.
    #[test]
    fn a_file_opens_at_its_line_as_each_editor_takes_it() {
        let (f, root) = (Path::new("src/main.rs"), Some(Path::new("/r")));
        let strs = |v: Vec<OsString>| -> Vec<String> {
            v.into_iter()
                .map(|s| s.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(
            strs(args(AtLine::Goto, f, Some(12), root)),
            ["/r", "-g", "src/main.rs:12"]
        );
        assert_eq!(
            strs(args(AtLine::Colon, f, Some(12), root)),
            ["/r", "src/main.rs:12"]
        );
        assert_eq!(
            strs(args(AtLine::Flag, f, Some(12), root)),
            ["--line", "12", "src/main.rs"]
        );
        assert_eq!(
            strs(args(AtLine::Xed, f, Some(12), None)),
            ["-l", "12", "src/main.rs"]
        );
        assert_eq!(strs(args(AtLine::Goto, f, None, None)), ["src/main.rs"]);
    }
}
