//! a1pa in a terminal: the window's conversations, connectors and settings, from a shell.
//!
//! One engine runs per data folder (`alpaa_engine::host`): the window's when it runs, else the
//! first terminal's. This one runs it or is the client of the one that does, and switches on its
//! own (a window that starts takes over; a host that quits leaves it to a client).
//!
//! `A1PA_DATA` holds everything elsewhere, as for the window; `A1PA_LANG` picks the language;
//! `A1PA_SCENARIO` fills a throwaway folder with a demo. `A1PA_TUI_DUMP=WxH` draws one screen
//! into text on stdout instead of taking the terminal (checks, without a window).
//! The colors: a1pa's own, dark or light as the window's setting says, or the terminal's own
//! (`[tui] theme`), where the terminal shows 24-bit colors (else its named ones;
//! `A1PA_TUI_COLORS` says which). `A1PA_TUI_THEME` (a development switch,
//! `theme::Theme::named`) fixes one. Links open on a click where the terminal says it can
//! (`look::links`), which the settings' `[tui] links` (`true`, `false`) overrides; Ctrl and a
//! click opens one in any terminal. `--inline` draws in the terminal's own scrollback, and
//! `--full-screen` on a screen of its own, whatever the settings' `[tui] inline` says.
//! `--continue` opens the conversation used last, `--conversation <id>` that one; quitting says
//! the conversation shown and the command that opens it again (`launch`, `app::start`).

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use alpaa_engine::config::Paths;
use alpaa_engine::host::{Front, FrontEvent};
use alpaa_engine::{Options, connect, demo, lang};
use alpaa_tui::app::App;
use alpaa_tui::frames::{restyle, run};
use alpaa_tui::look::{self, Setup};
use alpaa_tui::port::{FrontPort, Msg, Port};
use alpaa_tui::{term, theme, view};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn main() {
    // The same private-desktop launcher when a terminal hosts the engine.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::bench::ARG)
    {
        std::process::exit(alpaa_engine::bench::launch());
    }
    // Run by Claude Code as the hook that repairs its long Bash commands: no screen, no engine.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::hook::ARG)
    {
        std::process::exit(alpaa_engine::hook::main());
    }
    // Run by a1pa itself as the dictation's worker (the speech model in a process of its own):
    // no screen, no engine.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::dictation::worker::ARG)
    {
        std::process::exit(alpaa_engine::dictation::worker::main());
    }
    // Run by Claude Code or Codex, started outside a1pa, as the MCP server of the conversations:
    // a front end of the data folder with no screen (`outside`).
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::outside::ARG)
    {
        std::process::exit(alpaa_engine::outside::main());
    }
    // Run by a1pa itself as the watchdog of its CLIs (Windows): no screen, no engine.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::guard::ARG)
    {
        std::process::exit(alpaa_engine::guard::watchdog());
    }
    // Run by a1pa itself as the keeper of a command an agent left running: no screen, no engine.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::longrun::keeper::ARG)
    {
        std::process::exit(alpaa_engine::longrun::keeper::main());
    }
    // A command from a shell (`run`, `send`, `ls`, `wait`, `logs`, `stop`): a client of the
    // engine with no screen, that prints its answer and ends (`command_line`).
    // Owned: each argument, read once (one that is not Unicode reads as best it can).
    let words: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    // A first word that is no option is a command: one this version does not know says so with
    // the command line's usage, in the interface's language. `--help` says the whole help there.
    if words.first().is_some_and(|w| !w.starts_with('-'))
        || words.iter().any(|w| w == "--help" || w == "-h")
    {
        std::process::exit(alpaa_tui::command_line::main(words));
    }
    alpaa_engine::longrun::serve();
    // The CLIs this run starts get the watchdog.
    alpaa_engine::bench::serve();
    alpaa_engine::guard::serve();
    // Started by a command line when no engine ran: the folder's host, with no screen, as long
    // as work goes on (`command_line::hosted`).
    if words
        .first()
        .is_some_and(|w| w == alpaa_engine::command_line::hosted::ARG)
    {
        std::process::exit(alpaa_engine::command_line::hosted::main());
    }
    // SAFETY: first in `main`, before any thread is started: whether this run is a new version
    // on trial (`versions`).
    unsafe { alpaa_engine::versions::begin() };
    // The launch options, read before anything starts: a wrong one says so and ends.
    // Owned: each argument, read once (one that is not Unicode reads as best it can).
    let args = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned());
    let launched = match alpaa_tui::launch::options(args) {
        Ok(launch) => launch,
        Err(said) => {
            eprintln!("{said}");
            std::process::exit(alpaa_engine::versions::on_purpose(2));
        }
    };
    let scenario = std::env::var("A1PA_SCENARIO")
        .ok()
        .filter(|s| !s.is_empty());
    // Warnings to the data folder, the rest in memory: never on the screen the terminal draws.
    let logs = || alpaa_engine::logs::install(&data_paths(scenario.is_some()).data, false);
    // A new version on trial is watched, and the one before comes back if it does not start:
    // before anything else of this version that could fail.
    if let Some(code) =
        alpaa_engine::versions::watch(alpaa_engine::versions::Front::Terminal, &logs)
    {
        std::process::exit(code);
    }
    let paths = data_paths(scenario.is_some());
    let data = paths.data.clone();
    logs();
    // Another app has a1pa's work: said, and how to take it back.
    if alpaa_engine::moving::moved(&data).is_some() {
        lang::set(lang::resolve(
            alpaa_engine::config::Config::peek(&paths.config).language,
        ));
        println!("{}", alpaa_engine::command_line::said::moved());
        std::process::exit(alpaa_engine::versions::on_purpose(0));
    }
    let on_demo = scenario.is_some();
    let scenario_none = scenario.is_none();
    let options = move || Options {
        paths: paths.clone(),
        // The demo connector answers only on a demo scenario.
        factory: connect::factory(on_demo),
        pricer: connect::pricer(),
    };
    let (tx, rx) = mpsc::channel();
    let sink = tx.clone();
    let front = Arc::new(Front::start(&data, options, move |ev| {
        let msg = match ev {
            FrontEvent::Engine(ev) => Msg::Engine(ev),
            FrontEvent::Link(state) => Msg::Link(state),
        };
        let _ = sink.send(msg);
    }));
    if let (Some(s), Some(engine)) = (&scenario, front.engine()) {
        demo::seed(&engine, s);
    }
    let lang = match std::env::var("A1PA_LANG").ok().filter(|t| !t.is_empty()) {
        Some(tag) => lang::from_tag(&tag),
        None => lang::resolve(front.settings().language),
    };
    lang::set(lang);
    // A development switch fixes the theme (screens to compare); else the settings choose it.
    let fixed = std::env::var("A1PA_TUI_THEME")
        .ok()
        .filter(|t| !t.is_empty());
    if let Some(name) = &fixed {
        theme::set(theme::Theme::named(name));
    }

    let port = FrontPort {
        dictation: std::sync::OnceLock::new(),
        // Owned: the folder, kept by the port.
        data: data.clone(),
        front: front.clone(),
        tx: tx.clone(),
        listing: Default::default(),
    };
    // As last told: a client has them from its welcome, never waits on the host for them.
    let list = front.known_conversations();
    let connectors = front.known_connectors();
    // A host's list is the engine's; a client's, as last told, until its link says more.
    let told = front.engine().is_some() || !list.is_empty();
    let mut app = App::new(port, list, connectors);
    app.put_back = alpaa_engine::versions::put_back();
    app.layout.launched = launched.layout;
    if let Some(start) = launched.start {
        app.start_on(start, told);
    }

    let mut setup = Setup {
        truecolor: look::truecolor(),
        still: alpaa_engine::motion::reduced(),
        ..Setup::default()
    };
    if let Some(size) = std::env::var("A1PA_TUI_DUMP")
        .ok()
        .and_then(|s| parse_size(&s))
    {
        if fixed.is_none() {
            restyle(app.look, &app.signature, &setup);
        }
        dump(&mut app, &rx, size);
        app.save_drafts();
        front.quit();
        // A screen dumped, nothing drawn on a terminal: an end on purpose, never a failure.
        std::process::exit(0);
    }

    // What decides the colors and is not known yet: the system's appearance is read meanwhile,
    // on a thread of its own (`Msg::SystemDark`); the terminal's colors once it is taken.
    let wants = look::wants(app.look, &setup);
    if fixed.is_none() && wants.system {
        look::ask_system(tx.clone());
    }
    let terminal = match term::take(app.layout.inline()) {
        Ok(t) => t,
        Err(e) => {
            front.quit();
            eprintln!(
                "{}",
                alpaa_tui::texts::could_not_start().replace("{why}", &e.to_string())
            );
            // No terminal to draw on is the place's, not the version's: never rolled back for it.
            std::process::exit(alpaa_engine::versions::on_purpose(1));
        }
    };
    // Made before the first key: the models on this machine are read by the first Alt+D.
    let _ = app.port.dictation();
    // The folders a CLI worked in, for the folders' dialog, read beside the screen.
    app.port.worked_in();
    // The terminal's own colors, asked before the keys are read (its answer comes as keys).
    let asked = if fixed.is_none() && wants.colors {
        term::query_colors()
    } else {
        term::Asked::nothing()
    };
    setup.colors = asked.colors;
    // On a terminal only: a screen dumped (`A1PA_TUI_DUMP`) shows its links as text.
    let detected = look::links();
    setup.terminal_links = Some(detected);
    setup.links = front.settings().tui.links.unwrap_or(detected);
    app.setup = setup;
    term::read_input(tx.clone(), asked);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run(
            terminal,
            &mut app,
            &rx,
            &tx,
            &front,
            (fixed.is_some(), data.as_path()),
        )
    }));
    // What was typed reaches the engine, even after a panic (the terminal is given back
    // already); hosting, the turns stop where they are and the files are written, and a client
    // takes over the folder.
    app.save_drafts();
    let epilogue = (matches!(&result, Ok(Ok(_))) && scenario_none)
        .then(|| app.epilogue())
        .flatten();
    term::stop_input();
    // The terminal has no consumer now. Drop its view and event queue before preserving only
    // the live Front; engine events then fail to send instead of accumulating during the wait.
    drop(app);
    drop(rx);
    drop(tx);
    term::give_back();
    if result.is_ok() {
        keep_private_bench(&front);
    }
    // The user's own quit (its keys), unless a panic ended the run: a command that waits on
    // this host stops there (`Out::QuitByUser`).
    match &result {
        Ok(Ok(_)) => front.quit_by_user(),
        _ => front.quit(),
    }
    let Ok(result) = result else {
        std::process::exit(101);
    };
    if alpaa_engine::moving::moved(&data).is_some() {
        println!("{}", alpaa_engine::command_line::said::moved());
        std::process::exit(0);
    }
    // The conversation shown, and how to come back to it, where the shell takes over (never for
    // a demo's throwaway folder; a stdout gone takes nothing down).
    if let Some(line) = epilogue {
        use std::io::Write;
        let _ = writeln!(io::stdout(), "{line}");
    }
    if let Err(e) = result {
        eprintln!(
            "{}",
            alpaa_tui::texts::could_not_start().replace("{why}", &e.to_string())
        );
        std::process::exit(1);
    }
    // The engine's runtime is not waited for: what had to reach the disk did.
    std::process::exit(0);
}

/// A terminal host owns its private desktop and jobs for this whole process. A new terminal
/// or the phone can still reach this Front while the original terminal waits after Quit.
/// Not where the user moves the work to another app now: the windows close with it.
fn keep_private_bench(front: &Front) {
    let mut told = false;
    while !front.engine().is_some_and(|e| e.leaves_at_once())
        && !matches!(alpaa_engine::bench::has_windows(), Ok(false))
    {
        if !std::mem::replace(&mut told, true) {
            use std::io::Write;
            let _ = writeln!(
                io::stderr(),
                "{}",
                alpaa_engine::bench::said::terminal_keeps_open()
            );
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// One screen as text: the engine's events of the first moments, then a drawing.
fn dump(app: &mut App<FrontPort>, rx: &Receiver<Msg>, (w, h): (u16, u16)) {
    let wait = std::env::var("A1PA_TUI_WAIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1500);
    let end = Instant::now() + Duration::from_millis(wait);
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        if let Ok(msg) = rx.recv_timeout(left.min(Duration::from_millis(50))) {
            app.handle(msg);
        }
        app.tick(Instant::now());
    }
    let Ok(mut terminal) = Terminal::new(TestBackend::new(w, h));
    let mut cache = view::Cache::default();
    for _ in 0..2 {
        let _ = terminal.draw(|f| view::render(f, app, &mut cache));
    }
    let buffer = terminal.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..h {
        for x in 0..w {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    print!("{out}");
}

fn parse_size(s: &str) -> Option<(u16, u16)> {
    let (w, h) = s.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// Where everything lives: `A1PA_DATA` if set; for a demo without it, a throwaway folder (the
/// user's own data is never touched by a demo); else the user's own, shared with the window.
fn data_paths(demo: bool) -> Paths {
    match std::env::var("A1PA_DATA") {
        Ok(dir) if !dir.is_empty() => Paths::in_dir(Path::new(&dir)),
        _ if demo => {
            let dir = std::env::temp_dir().join(format!("a1pa-tui-{}", std::process::id()));
            Paths::in_dir(&dir)
        }
        _ => Paths::detect(),
    }
}
