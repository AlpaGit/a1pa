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

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use alpaa_engine::config::Paths;
use alpaa_engine::host::{Front, FrontEvent, LinkState};
use alpaa_engine::palette::Signature;
use alpaa_engine::{Options, connect, demo, lang};
use alpaa_tui::app::App;
use alpaa_tui::inline::Inline;
use alpaa_tui::look::{self, Setup};
use alpaa_tui::port::{FrontPort, Msg, Port};
use alpaa_tui::{term, theme, view};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn main() {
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
    // SAFETY: first in `main`, before any thread is started: whether this run is a new version
    // on trial (`versions`).
    unsafe { alpaa_engine::versions::begin() };
    // The launch options, read before anything starts: a wrong one says so and ends.
    // Owned: each argument, read once (one that is not Unicode reads as best it can).
    let args = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned());
    let launched = match launch_options(args) {
        Ok(layout) => layout,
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
    let on_demo = scenario.is_some();
    let options = move || Options {
        paths: paths.clone(),
        // The demo connector answers only on a demo scenario.
        factory: connect::factory(on_demo),
        pricer: connect::pricer(),
        features: Default::default(),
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
    let mut app = App::new(port, list, connectors);
    app.put_back = alpaa_engine::versions::put_back();
    app.layout.launched = launched;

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
        run(terminal, &mut app, &rx, &tx, &front, fixed.is_some())
    }));
    // What was typed reaches the engine, even after a panic (the terminal is given back
    // already); hosting, the turns stop where they are and the files are written, and a client
    // takes over the folder.
    app.save_drafts();
    front.quit();
    term::give_back();
    let Ok(result) = result else {
        std::process::exit(101);
    };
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

/// Where the terminal draws: on a screen of its own, or in its own scrollback.
enum Screen {
    Full(term::Term),
    /// Boxed: its off-screen foot is larger than the full screen's terminal; made once per
    /// switch.
    Inline(Box<Inline>),
}

/// Draws, then waits for what comes (keys, the engine, a timer), until the user quits.
fn run(
    terminal: term::Term,
    app: &mut App<FrontPort>,
    rx: &Receiver<Msg>,
    tx: &Sender<Msg>,
    front: &Front,
    fixed: bool,
) -> io::Result<()> {
    let mut screen = match app.layout.inline() {
        true => Screen::Inline(Box::new(Inline::new())),
        false => Screen::Full(terminal),
    };
    let result = draw_loop(&mut screen, app, rx, tx, front, fixed);
    // In the terminal's own scrollback, the foot goes: the shell's prompt follows the thread.
    if let Screen::Inline(inline) = &mut screen {
        let _ = inline.clear(&mut io::stdout());
    }
    result
}

fn draw_loop(
    screen: &mut Screen,
    app: &mut App<FrontPort>,
    rx: &Receiver<Msg>,
    tx: &Sender<Msg>,
    front: &Front,
    fixed: bool,
) -> io::Result<()> {
    let mut cache = view::Cache::default();
    let mut shown = None;
    // The terminal said its size changed since the last frame (inline: its lines may have been
    // cut anew).
    let mut resized = false;
    // Until the first screen is drawn: a run on trial then has shown itself.
    let mut first = true;
    // What came while the terminal was taken: the system's appearance, read meanwhile, is in
    // the first frame; the rest is taken once it is drawn.
    let mut early = Vec::new();
    while let Ok(msg) = rx.try_recv() {
        match msg {
            Msg::SystemDark(_) | Msg::Colors(_) => app.handle(msg),
            other => early.push(other),
        }
    }
    loop {
        // What the colors' settings, or the terminal back in focus, ask: its colors (the
        // answer comes as keys, then as `Msg::Colors`), the system's appearance.
        let asks = std::mem::take(&mut app.asks);
        if !fixed && asks.colors {
            term::ask_again(&mut io::stdout());
        }
        if !fixed && asks.system {
            look::ask_system(tx.clone());
        }
        // The colors the settings ask for (the window may have changed dark and light, or the
        // signature color).
        let look = (app.look, app.signature.clone(), app.setup);
        if !fixed && shown.as_ref() != Some(&look) {
            restyle(look.0, &look.1, &look.2);
            shown = Some(look);
        }
        // The layout the settings or the palette ask for: the terminal switches on the spot.
        switch_screen(screen, app, &mut cache)?;
        match screen {
            Screen::Full(terminal) => {
                terminal.draw(|f| view::render(f, app, &mut cache))?;
            }
            Screen::Inline(inline) => {
                let size = crossterm::terminal::size()?;
                inline.draw(&mut io::stdout(), app, &mut cache, size, resized)?;
                resized = false;
            }
        }
        // What was just copied (a selection let go, the last reply): the system's clipboard, and
        // the terminal's own.
        if let Some(text) = app.take_copied(Instant::now()) {
            term::copy(&mut io::stdout(), &text);
            // Drawn again at once: the status line says it was copied.
            continue;
        }
        if std::mem::take(&mut first) {
            // A real screen drawn: a run on trial passes a few seconds later (`versions`).
            alpaa_engine::versions::started();
        }
        for msg in early.drain(..) {
            resized |= take(app, msg, front);
        }
        match rx.recv_timeout(app.next_tick(Instant::now())) {
            Ok(msg) => resized |= take(app, msg, front),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        // What already came is taken before drawing again: a burst is one frame.
        while !app.quit
            && let Ok(msg) = rx.try_recv()
        {
            resized |= take(app, msg, front);
        }
        app.tick(Instant::now());
        if app.quit {
            return Ok(());
        }
    }
}

/// Puts the terminal in the layout asked (`inline`), if it is not in it: the foot taken off for
/// the full screen, the alternate screen left for the scrollback (where the thread is written
/// again).
fn switch_screen(
    screen: &mut Screen,
    app: &mut App<FrontPort>,
    cache: &mut view::Cache,
) -> io::Result<()> {
    let inline = app.layout.inline();
    match screen {
        Screen::Inline(now) if !inline => {
            now.clear(&mut io::stdout())?;
            match term::to_full() {
                Ok(full) => {
                    *screen = Screen::Full(full);
                    *cache = view::Cache::default();
                }
                // No screen of its own to be had: the terminal stays in its scrollback, as it
                // was (the foot drawn again at the next frame), and stops asking.
                Err(e) => {
                    tracing::warn!("the full screen could not be taken: {e}");
                    app.layout.launched = Some(true);
                    **now = Inline::new();
                }
            }
        }
        Screen::Full(_) if inline => {
            term::to_inline();
            *screen = Screen::Inline(Box::new(Inline::new()));
            *cache = view::Cache::default();
        }
        _ => {}
    }
    Ok(())
}

/// The launch options: the layout asked for this run (None: as the settings say), or what to
/// say for an option this version does not know.
fn launch_options(args: impl Iterator<Item = String>) -> Result<Option<bool>, String> {
    let mut layout = None;
    for arg in args {
        match arg.as_str() {
            "--inline" | "-i" => layout = Some(true),
            "--full-screen" | "--fullscreen" => layout = Some(false),
            "--help" | "-h" => {
                println!("{}", alpaa_tui::texts::usage_line());
                std::process::exit(0);
            }
            other => {
                let said = alpaa_tui::texts::unknown_option().replace("{arg}", other);
                return Err(format!("{said}\n{}", alpaa_tui::texts::usage_line()));
            }
        }
    }
    Ok(layout)
}

/// Takes what came; answers whether the terminal said it changed size.
fn take(app: &mut App<FrontPort>, msg: Msg, front: &Front) -> bool {
    // Hosting from now on (at start, or a host gone): the checks are this process's.
    let hosting = matches!(msg, Msg::Link(LinkState::Hosting));
    let resized = matches!(msg, Msg::Term(crossterm::event::Event::Resize(..)));
    app.handle(msg);
    if hosting {
        checks(front);
    }
    resized
}

/// While this process runs the engine, once the screen is up (its link comes after the first
/// drawing): the accounts' sign-in and plan windows (a CLI each, never a model call), the API
/// keys' model lists (a light request each), and a1pa's own Git Bash where the agents need one,
/// as the window does.
fn checks(front: &Front) {
    if let Some(engine) = front.engine() {
        engine.read_plans(connect::plan_reader());
        // An API key's models, as its provider lists them (no model call, nothing billed).
        engine.read_models(alpaa_engine::key_models::reader());
        // A ChatGPT account's banked resets, spent on the user's gesture alone (Usage).
        engine.spend_resets(connect::reset_spender());
        engine.check_accounts();
        engine.keep_git_bash();
    }
}

/// Draws with the theme the settings ask for, on what was found of the terminal and the system,
/// with their signature color.
fn restyle(look: look::Look, signature: &Signature, setup: &Setup) {
    theme::set(theme::choose(look, setup).signed(signature));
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
