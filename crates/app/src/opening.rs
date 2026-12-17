//! The engine started, then the workspace on it: in a window at once, or, for a1pa's background
//! mode (`alpaa_engine::command_line::hosted::BACKGROUND`, started by the command line), with no
//! window until the sign's Open, a second launch or the Dock asks for it (`background`).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_engine::config::{Paths, ThemeChoice};
use alpaa_engine::{Engine, Options, demo};
use alpaa_ui::ThemeMode;
use gpui::{AnyWindowHandle, App, AppContext, Application, Entity, Window};

use crate::appearance::{theme_mode, window_options, window_size};
use crate::model::Model;
use crate::waiting::START_FAILED;
use crate::workspace::Workspace;
use crate::{
    actions, background, composer, edges, instance, made_theme, screen, script, settings, strings,
    typing, user_keys,
};

/// The terminals on the same data folder are served by this run's engine, and a second launch
/// brings its window to the front, opening it if a1pa ran with none (never a scripted run's,
/// `instance::claim_quietly`).
fn come_forward_on_request(first: instance::First, engine: Arc<Engine>, cx: &mut App) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    first.serve(engine, move || {
        // Coming back: a1pa working behind its closed window never quits under it meanwhile.
        background::opening();
        let _ = tx.send(());
    });
    // A second launch reaches it: closing may hide it from now on.
    background::reachable();
    cx.spawn(async move |cx| {
        while rx.recv().await.is_some() {
            // Shown again if a1pa worked behind its closed window, and brought to the front.
            let _ = cx.update(|cx| {
                if let Some(window) = background::main_window(cx) {
                    let _ = window.update(cx, |_, window, cx| background::come_forward(window, cx));
                }
            });
        }
    })
    .detach();
}

/// Once the window's first frame is on screen, `shown` runs: never on the way to it (AGENTS.md
/// §8). A frame callback runs before that frame is drawn, so the second one runs once the first
/// frame is shown. A window that draws no frame (started hidden) gets it after `LATEST`.
fn after_first_frame(window: &Window, cx: &mut App, shown: impl FnOnce() + 'static) {
    const LATEST: Duration = Duration::from_secs(3);
    type Once = Rc<Cell<Option<Box<dyn FnOnce()>>>>;
    // Shared on the app's thread: the frame's callback and the timer, whichever comes first.
    let shown: Once = Rc::new(Cell::new(Some(Box::new(shown))));
    let once = Rc::clone(&shown);
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |_, _| {
            if let Some(f) = once.take() {
                f();
            }
        });
    });
    cx.spawn(async move |cx| {
        cx.background_executor().timer(LATEST).await;
        if let Some(f) = shown.take() {
            f();
        }
    })
    .detach();
}

/// What waits for the window (or, in the background mode, runs at once): the accounts' sign-in
/// checks and plan windows (each a CLI started, never a model call), the API keys' model lists (a
/// light request each), a1pa's own Git Bash where the agents need one (`own_git`), and, when
/// asked (`A1PA_STARTUP`, a file), how long the window took: milliseconds from `main` to the
/// first frame shown, to the engine started, and the first frame's time (ms since the epoch, to
/// compare with when the process was launched).
fn on_shown(engine: &Engine, started: Instant, engine_ready: Duration) {
    engine.read_plans(alpaa_engine::connect::plan_reader());
    // An API key's models, as its provider lists them (no model call, nothing billed).
    engine.read_models(alpaa_engine::key_models::reader());
    // The commands an account's CLI announces in a conversation's folders, read when the list at
    // `/` opens there (no model call).
    engine.read_commands(alpaa_engine::connect::command_reader());
    // A ChatGPT account's banked resets, spent on the user's gesture alone (Usage).
    engine.spend_resets(alpaa_engine::connect::reset_spender());
    // A ChatGPT account's images, made by its Codex when an agent asks for one.
    engine.make_images(alpaa_engine::connect::image_maker());
    // The trash's upkeep, which erases the sessions of what it deletes for good.
    engine.erase_sessions(alpaa_engine::connect::session_eraser());
    engine.check_accounts();
    engine.keep_git_bash();
    // Knows when a newer version is put in place, and looks for one a while after this start.
    engine.keep_updated();
    // The scratch folders of a1pa's calls that ended processes left behind, away.
    engine.tidy_scratch();
    if let Some(file) = std::env::var_os("A1PA_STARTUP") {
        let ms = started.elapsed().as_millis();
        let engine_ms = engine_ready.as_millis();
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        // Off the UI thread: no disk on it, ever.
        std::thread::spawn(move || {
            if let Err(e) = std::fs::write(&file, format!("{ms} {at} {engine_ms}\n")) {
                tracing::warn!("startup time: {e}");
            }
        });
    }
}

/// The engine started, and what the window needs from the environment.
pub(crate) struct Ready {
    engine: Arc<Engine>,
    events: tokio::sync::mpsc::UnboundedReceiver<alpaa_engine::EngineEvent>,
    instance: Option<instance::First>,
    engine_ready: Duration,
    theme_env: Option<String>,
    window_env: Option<String>,
}

/// Starts the engine and sets what a capture asks for. None: it could not start (said on the
/// console).
pub(crate) fn start(
    paths: Paths,
    instance: Option<instance::First>,
    started: Instant,
) -> Option<Ready> {
    start_with(paths, instance, started, true)
}

/// `start`, reading the login shell's environment only when `login` (never for the background
/// mode: the command that started it gave its own).
fn start_with(
    paths: Paths,
    instance: Option<instance::First>,
    started: Instant,
    login: bool,
) -> Option<Ready> {
    // Started from the Dock or a launcher (macOS, Linux): the login shell's environment, read
    // beside the first frame; the connectors wait for it. Never for a capture or a script, whose
    // environment is set on purpose and whose machine is pretended.
    if login
        && alpaa_engine::login_env::wanted()
        && !crate::scripted()
        && std::env::var_os("A1PA_CAPTURE").is_none()
    {
        alpaa_engine::login_env::load();
    }
    let options = Options {
        paths,
        // The demo connector answers only on a demo scenario.
        factory: alpaa_engine::connect::factory(std::env::var_os("A1PA_SCENARIO").is_some()),
        pricer: alpaa_engine::connect::pricer(),
    };
    let (engine, events) = match Engine::start(options) {
        Ok(e) => e,
        Err(e) => {
            // Written at once: the process ends right after, its log writer with it.
            alpaa_engine::logs::warn_at_once(&format!("a1pa could not start its engine: {e}"));
            eprintln!("a1pa could not start its engine: {e}");
            return None;
        }
    };
    // Reproducible states for screenshots and tests: a scenario, and folders for the git panel
    // (separated by ";").
    if let Ok(s) = std::env::var("A1PA_SCENARIO") {
        demo::seed(&engine, &s);
    }
    if let Ok(folders) = std::env::var("A1PA_FOLDER")
        && let Some(latest) = engine
            .conversations()
            .into_iter()
            .find(|m| m.trashed.is_none())
    {
        for folder in folders.split(';').map(str::trim).filter(|f| !f.is_empty()) {
            engine.add_folder(&latest.id, folder.into());
        }
    }
    let engine = Arc::new(engine);
    let engine_ready = started.elapsed();
    // The interface speaks the language the user picked, else the system's (a capture may ask
    // for one with A1PA_LANG).
    let lang = match std::env::var("A1PA_LANG").ok().as_deref() {
        Some(tag) if !tag.is_empty() => alpaa_engine::lang::from_tag(tag),
        _ => alpaa_engine::lang::resolve(engine.config().language),
    };
    alpaa_engine::lang::set(lang);
    let theme_env = std::env::var("A1PA_THEME").ok();
    // A theme asked for a capture is the one the settings show too (the data is throwaway).
    if let Some(choice) = match theme_env.as_deref() {
        Some("light") => Some(ThemeChoice::Light),
        Some("dark") => Some(ThemeChoice::Dark),
        _ => None,
    } {
        engine.set_config(|c| c.theme = choice);
    }
    // So is a signature color (`A1PA_SIGNATURE`: a preset's key, `none`, `#rrggbb`).
    if let Some(signature) = std::env::var("A1PA_SIGNATURE")
        .ok()
        .filter(|s| !s.is_empty())
    {
        engine.set_signature(alpaa_engine::palette::Signature::parse(&signature));
    }
    Some(Ready {
        engine,
        events,
        instance,
        engine_ready,
        theme_env,
        window_env: std::env::var("A1PA_WINDOW").ok(),
    })
}

/// What every window of this run is opened from, made once with the engine: the model, and what
/// the first window and the first frame do once.
struct Shell {
    engine: Arc<Engine>,
    model: Entity<Model>,
    window_env: Option<String>,
    started: Instant,
    engine_ready: Duration,
    /// The conversations to show were chosen (the first window opened).
    chosen: Cell<bool>,
    /// What waits for the window ran (`on_shown`): once per run.
    shown: Rc<Cell<bool>>,
}

/// The theme, the keys, the model and the run's hooks, on the engine started: everything but a
/// window.
fn prepare(ready: Ready, started: Instant, cx: &mut App) -> (Rc<Shell>, Option<instance::First>) {
    let Ready {
        engine,
        events,
        instance,
        engine_ready,
        theme_env,
        window_env,
    } = ready;
    // A theme of one's own is the engine's palette, the one the terminal draws.
    alpaa_ui::theme::set_maker(made_theme::made, cx);
    alpaa_ui::theme::set_mode(theme_mode(theme_env.as_deref(), &engine.config()), cx);
    alpaa_ui::theme::set_text_scale(engine.config().text_scale(), cx);
    // The system's own "no animations" (AGENTS.md §4: reducing animations is respected).
    alpaa_ui::theme::set_reduce_motion(screen::animations_off(), cx);
    // The user's own keys over a1pa's, from the settings' folder.
    if let Some(dir) = engine.paths().config.parent() {
        user_keys::follow(dir, cx);
    }
    // Shared: the model, the window's handlers and the quit hook each hold the one engine.
    let model = Model::new(Arc::clone(&engine), events, cx);
    settings::follow_signature(&model, cx);
    crate::appearance::follow_look(&model, cx);
    background::listen(cx);
    // Closing quits as it always did, where the system would keep a windowless app (macOS).
    cx.on_window_closed(background::closed).detach();
    crate::quitting::install(&engine, cx);
    cx.on_app_quit(|cx| {
        crate::quitting::last_chance(cx);
        async {}
    })
    .detach();
    // Shared on the app's thread: every window of the run opens from it, and the first frame's
    // callback reads what ran once.
    let shell = Rc::new(Shell {
        engine,
        model,
        window_env,
        started,
        engine_ready,
        chosen: Cell::new(false),
        shown: Rc::new(Cell::new(false)),
    });
    (shell, instance)
}

/// The workspace in a new window, or in the window shown while this run waited for the running
/// a1pa (`waiting`). None: it could not open (said on the console).
fn open_window(
    shell: &Shell,
    waiting: Option<AnyWindowHandle>,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let model = &shell.model;
    // The panes the last run left, else the last conversation used; none: a fresh one. Once, for
    // the first window: one opened again keeps what the model shows.
    if !shell.chosen.replace(true) {
        let first = model.read(cx).visible().next().map(|m| m.id.clone());
        model.update(cx, |m, cx| match (m.current.is_some(), first) {
            (true, _) => m.open_panes(cx),
            (false, Some(id)) => m.select(&id, cx),
            (false, None) => {
                m.new_conversation(cx);
            }
        });
    }
    // What the window does with the engine, whichever window it is.
    let wire = |window: &mut Window, cx: &mut App| {
        // Closing the window hands the engine the drafts typed last; while something keeps
        // a1pa working, the window hides instead, a sign showing what (`background`).
        window.on_window_should_close(cx, {
            // Shared: the handler outlives this call.
            let engine = Arc::clone(&shell.engine);
            move |window, cx| {
                if crate::quitting::ready() {
                    return true;
                }
                composer::flush_drafts(&engine, cx);
                if !background::closing(&engine, window, cx) {
                    return false;
                }
                if cx.windows().len() > 1 {
                    return true;
                }
                background::quit(cx);
                false
            }
        });
        // "System" follows the operating system while the app runs (AGENTS.md §4), not only
        // as it was at the start. Shared: the observer outlives this call.
        let follow = Arc::clone(&shell.engine);
        window
            .observe_window_appearance(move |_, cx| {
                if follow.config().theme == ThemeChoice::System {
                    alpaa_ui::theme::set_mode(ThemeMode::System, cx);
                }
            })
            .detach();
        // Shared: the first frame's callback outlives this call; what waits for the window runs
        // once per run (the background mode ran it already).
        let (engine, shown) = (Arc::clone(&shell.engine), Rc::clone(&shell.shown));
        let (started, engine_ready) = (shell.started, shell.engine_ready);
        after_first_frame(window, cx, move || {
            screen::mark_shown();
            if !shown.replace(true) {
                on_shown(&engine, started, engine_ready);
            }
        });
    };
    let opened = match waiting {
        Some(handle) => handle
            .update(cx, |_, window, cx| {
                wire(window, cx);
                window.replace_root(cx, |window, cx| Workspace::new(model.clone(), window, cx));
            })
            .ok()
            .map(|()| handle),
        None => {
            let options = window_options(shell.window_env.as_deref(), cx);
            match cx.open_window(options, |window, cx| {
                if screen::capture() {
                    let (w, h) = window_size(shell.window_env.as_deref());
                    screen::show_unseen(window, w, h);
                }
                screen::until_first_frame(window, cx);
                screen::trial_on_first_frame(window);
                edges::widen(window);
                typing::hook(window);
                wire(window, cx);
                cx.new(|cx| Workspace::new(model.clone(), window, cx))
            }) {
                Ok(handle) => Some(handle.into()),
                Err(e) => {
                    alpaa_engine::logs::warn_at_once(&format!(
                        "a1pa could not open its window: {e}"
                    ));
                    eprintln!("a1pa could not open its window: {e}");
                    START_FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
                    None
                }
            }
        }
    };
    let handle = opened?;
    background::set_window(handle, cx);
    script::start(handle, &shell.engine, cx);
    Some(handle)
}

/// The workspace on the engine: in a new window, or in the window shown while this run waited
/// for the running a1pa (`waiting`).
pub(crate) fn open_workspace(
    ready: Ready,
    started: Instant,
    waiting: Option<AnyWindowHandle>,
    cx: &mut App,
) {
    let (shell, instance) = prepare(ready, started, cx);
    if let Some(first) = instance {
        come_forward_on_request(first, Arc::clone(&shell.engine), cx);
    }
    if open_window(&shell, waiting, cx).is_none() {
        background::quit_by_itself(cx);
    }
}

/// a1pa's background mode, started by the command line (`hosted::BACKGROUND`): the engine hosts
/// the data folder with no window, the sign says so, and the window opens on its Open, a second
/// launch, or the Dock (`background::main_window`). Never brings another a1pa forward: on a
/// folder another one holds, it ends (the command reaches that one). What the process returns.
pub(crate) fn background_main() -> i32 {
    let started = Instant::now();
    let paths = alpaa_engine::command_line::hosted::paths();
    alpaa_engine::logs::install(&paths.data, cfg!(debug_assertions));
    alpaa_ui::strings::set_words(strings::ui_word);
    // A launch of a1pa later brings this one's window up: never a quiet claim. Asked a few times:
    // a command's `ls` may hold the folder's lock for a moment (`host::held`).
    let mut first = None;
    for _ in 0..5 {
        first = alpaa_engine::host::try_take(&paths.data).map(instance::First::of);
        if first.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    // Another front end holds the folder: the command reaches it.
    let Some(first) = first else {
        return 0;
    };
    let Some(ready) = start_with(paths, Some(first), started, false) else {
        return 1;
    };
    let app = Application::new().with_assets(alpaa_ui::Assets);
    // The Dock's icon clicked (macOS, no window open): the window opens.
    app.on_reopen(background::dock_clicked);
    app.run(move |cx: &mut App| {
        alpaa_ui::init(cx);
        actions::bind(cx);
        let (shell, instance) = prepare(ready, started, cx);
        // The window, once asked for: opened from what was made with the engine. Shared: the
        // opener lives as long as the run.
        let opener = Rc::clone(&shell);
        background::set_opener(move |cx| open_window(&opener, None, cx), cx);
        if let Some(first) = instance {
            come_forward_on_request(first, Arc::clone(&shell.engine), cx);
        }
        // What waits for a window runs at once: no window may ever open.
        shell.shown.set(true);
        on_shown(&shell.engine, started, shell.engine_ready);
        background::away_from_start(&shell.engine, cx);
        // It hosts for the command line: what a first image is to the window, for its trial.
        alpaa_engine::versions::started();
    });
    crate::quitting::finish_after_loop();
    0
}
