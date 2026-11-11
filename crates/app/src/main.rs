//! a1pa: the window, the engine behind it, the theme.

// A window app: no console opens beside it (debug builds keep theirs, for the logs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod appearance;
mod background;
mod clear;
mod clock;
mod composer;
mod connect;
mod dictation;
mod edges;
mod family;
mod frames;
mod git_panel;
mod guard;
mod hooks;
mod import_pick;
mod inspector;
mod instance;
mod joining;
mod made_theme;
mod model;
mod notify;
mod palette;
mod phone;
mod phone_code;
mod providers;
mod screen;
mod script;
mod settings;
mod side_chat;
mod spend;
mod strings;
mod thread;
mod trash;
mod user_keys;
mod waiting;
mod worklist_panel;
mod workspace;

#[cfg(test)]
mod theme_values;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_engine::config::{Paths, ThemeChoice};
use alpaa_engine::{Engine, Options, demo};
use alpaa_ui::ThemeMode;
use gpui::{AnyWindowHandle, App, AppContext, Application, Window};

pub use appearance::{cycle_theme, set_language, set_theme};
use appearance::{theme_mode, window_options, window_size};
use waiting::{START_FAILED, wait_then_open};

use crate::model::Model;
use crate::workspace::Workspace;

/// The terminals on the same data folder are served by this window's engine, and a second
/// launch brings this window to the front (never a scripted run's, `instance::claim_quietly`).
fn come_forward_on_request(
    first: instance::First,
    engine: Arc<Engine>,
    window: AnyWindowHandle,
    cx: &mut App,
) {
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
            let _ = window.update(cx, |_, window, _| background::come_forward(window));
        }
    })
    .detach();
}

/// A run started by a script or on a demo scenario (screenshots, visual checks): it never
/// hands over to the user's own a1pa, never brings anything to the front, and never
/// touches the user's data.
fn scripted() -> bool {
    std::env::var_os("A1PA_SCRIPT").is_some() || std::env::var_os("A1PA_SCENARIO").is_some()
}

/// Where everything lives: `data` (`A1PA_DATA`) if set; for a scripted run without it, a
/// throwaway folder of its own; else the user's own.
fn data_paths(data: Option<&str>, scripted: bool) -> Paths {
    match data {
        Some(dir) if !dir.is_empty() => Paths::in_dir(Path::new(dir)),
        _ if scripted => {
            let dir = std::env::temp_dir().join(format!("a1pa-script-{}", std::process::id()));
            Paths::in_dir(&dir)
        }
        _ => Paths::detect(),
    }
}

/// How this run starts.
enum Claimed {
    /// At once: hosting its folder (or alone, a folder it can't hold).
    Now(Option<instance::First>),
    /// The running a1pa does not answer yet: the window shows at once, calm, and the engine
    /// starts once this run hosts.
    Later(alpaa_engine::host::Knocking),
}

/// This run among the instances on its data folder (docs/MEMORY.md §2.4): a second launch hands
/// over to the first, which comes to the front, and quits (None). A scripted run never asks
/// anything to come forward: it hosts its folder if it is free (a terminal started on it is its
/// client, for captures), else it does not run, never as a second engine beside the first.
fn claim(paths: &Paths, scripted: bool) -> Option<Claimed> {
    if scripted {
        let first = instance::claim_quietly(&paths.data);
        if first.is_none() {
            eprintln!(
                "a1pa: {} is in use by another a1pa; a scripted run needs a folder of its own",
                paths.data.display()
            );
        }
        return first.map(|f| Claimed::Now(Some(f)));
    }
    match instance::claim(&paths.data) {
        instance::Claim::First(first) => Some(Claimed::Now(Some(first))),
        instance::Claim::HandedOver => None,
        instance::Claim::Alone => Some(Claimed::Now(None)),
        instance::Claim::Busy(knocking) => Some(Claimed::Later(knocking)),
    }
}

/// Once the window's first frame is on screen, `shown` runs: never on the way to it (AGENTS.md
/// §8). A frame callback runs before that frame is drawn, so the second one runs once the first
/// frame is shown. A window that draws no frame (started hidden) gets it after `LATEST`.
fn after_first_frame(window: &Window, cx: &mut App, shown: impl FnOnce() + 'static) {
    const LATEST: Duration = Duration::from_secs(3);
    type Once = Rc<Cell<Option<Box<dyn FnOnce()>>>>;
    let shown: Once = Rc::new(Cell::new(Some(Box::new(shown))));
    let once = shown.clone();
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

/// What waits for the window: the accounts' sign-in checks and plan windows (each a CLI started,
/// never a model call), the API keys' model lists (a light request each), a1pa's own Git Bash
/// where the agents need one (`own_git`), and, when asked (`A1PA_STARTUP`, a file), how long the
/// window took: milliseconds from `main` to the first frame shown, to the engine started, and the
/// first frame's time (ms since the epoch, to compare with when the process was launched).
fn on_shown(engine: &Engine, started: Instant, engine_ready: Duration) {
    engine.read_plans(alpaa_engine::connect::plan_reader());
    // An API key's models, as its provider lists them (no model call, nothing billed).
    engine.read_models(alpaa_engine::key_models::reader());
    // The commands an account's CLI announces in a conversation's folders, read when the list at
    // `/` opens there (no model call).
    engine.read_commands(alpaa_engine::connect::command_reader());
    // A ChatGPT account's banked resets, spent on the user's gesture alone (Usage).
    engine.spend_resets(alpaa_engine::connect::reset_spender());
    engine.check_accounts();
    engine.keep_git_bash();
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
struct Ready {
    engine: Arc<Engine>,
    events: tokio::sync::mpsc::UnboundedReceiver<alpaa_engine::EngineEvent>,
    instance: Option<instance::First>,
    engine_ready: Duration,
    theme_env: Option<String>,
    window_env: Option<String>,
}

/// Starts the engine and sets what a capture asks for. None: it could not start (said on the
/// console).
fn start(paths: Paths, instance: Option<instance::First>, started: Instant) -> Option<Ready> {
    // Started from the Dock or a launcher (macOS, Linux): the login shell's environment, read
    // beside the first frame; the connectors wait for it. Never for a capture or a script, whose
    // environment is set on purpose and whose machine is pretended.
    if alpaa_engine::login_env::wanted()
        && !scripted()
        && std::env::var_os("A1PA_CAPTURE").is_none()
    {
        alpaa_engine::login_env::load();
    }
    let options = Options {
        paths,
        // The demo connector answers only on a demo scenario.
        factory: alpaa_engine::connect::factory(std::env::var_os("A1PA_SCENARIO").is_some()),
        pricer: alpaa_engine::connect::pricer(),
        features: Default::default(),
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
    if let (Ok(folders), Some(latest)) = (
        std::env::var("A1PA_FOLDER"),
        engine
            .conversations()
            .into_iter()
            .find(|m| m.trashed.is_none()),
    ) {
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

/// The workspace on the engine: in a new window, or in the window shown while this run waited
/// for the running a1pa (`waiting`).
fn open_workspace(ready: Ready, started: Instant, waiting: Option<AnyWindowHandle>, cx: &mut App) {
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
    // The panes the last run left, else the last conversation used; none: a fresh one.
    let first = model.read(cx).visible().next().map(|m| m.id.clone());
    model.update(cx, |m, cx| match (m.current.is_some(), first) {
        (true, _) => m.open_panes(cx),
        (false, Some(id)) => m.select(&id, cx),
        (false, None) => {
            m.new_conversation(cx);
        }
    });
    // What the window does with the engine, whichever window it is.
    let wire = {
        let engine = Arc::clone(&engine);
        move |window: &mut Window, cx: &mut App| {
            // Closing the window hands the engine the drafts typed last; while something keeps
            // a1pa working, the window hides instead, a sign showing what (`background`).
            window.on_window_should_close(cx, {
                let engine = Arc::clone(&engine);
                move |window, cx| {
                    composer::flush_drafts(&engine, cx);
                    background::closing(&engine, window, cx)
                }
            });
            // "System" follows the operating system while the app runs (AGENTS.md §4), not only
            // as it was at the start. Shared: the observer outlives this call.
            let follow = Arc::clone(&engine);
            window
                .observe_window_appearance(move |_, cx| {
                    if follow.config().theme == ThemeChoice::System {
                        alpaa_ui::theme::set_mode(ThemeMode::System, cx);
                    }
                })
                .detach();
            after_first_frame(window, cx, move || {
                screen::mark_shown();
                on_shown(&engine, started, engine_ready);
            });
        }
    };
    let opened: Option<AnyWindowHandle> = match waiting {
        Some(handle) => handle
            .update(cx, |_, window, cx| {
                wire(window, cx);
                window.replace_root(cx, |window, cx| Workspace::new(model.clone(), window, cx));
            })
            .ok()
            .map(|()| handle),
        None => {
            let options = window_options(window_env.as_deref(), cx);
            match cx.open_window(options, |window, cx| {
                if screen::capture() {
                    let (w, h) = window_size(window_env.as_deref());
                    screen::show_unseen(window, w, h);
                }
                screen::until_first_frame(window, cx);
                screen::trial_on_first_frame(window);
                edges::widen(window);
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
    let Some(handle) = opened else {
        cx.quit();
        return;
    };
    if let Some(first) = instance {
        come_forward_on_request(first, Arc::clone(&engine), handle, cx);
    }
    background::listen(handle, cx);
    script::start(handle, cx);
    cx.on_app_quit({
        let engine = Arc::clone(&engine);
        move |cx| {
            // The drafts typed in the last moment first: shutdown writes them.
            composer::flush_drafts(&engine, cx);
            // No terminal's command runs once the engine stops: each is asked again of
            // the terminal that takes the folder.
            instance::close();
            engine.shutdown();
            async {}
        }
    })
    .detach();
}

fn main() {
    // Run by the user's login shell to print the environment it gives (`login_env`): no window,
    // no engine, nothing else.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::login_env::ARG)
    {
        std::process::exit(alpaa_engine::login_env::print());
    }
    // Run by Claude Code as the hook that repairs its long Bash commands: no window, no engine.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::hook::ARG)
    {
        std::process::exit(alpaa_engine::hook::main());
    }
    // Run by a1pa itself as the dictation's worker (the speech model in a process of its own):
    // no window, no engine.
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
    let started = Instant::now();
    // Warnings to the data folder, the rest in memory; a debug build's console shows them all.
    let logs = || {
        let data = std::env::var("A1PA_DATA").ok();
        let paths = data_paths(data.as_deref(), scripted());
        alpaa_engine::logs::install(&paths.data, cfg!(debug_assertions));
    };
    // A new version on trial is watched, and the one before comes back if it does not start:
    // before anything else of this version that could fail.
    if let Some(code) = alpaa_engine::versions::watch(alpaa_engine::versions::Front::Window, &logs)
    {
        std::process::exit(code);
    }
    // The `ui` crate's words come from the app's texts, in the interface's language.
    alpaa_ui::strings::set_words(strings::ui_word);
    let scripted = scripted();
    let paths = data_paths(std::env::var("A1PA_DATA").ok().as_deref(), scripted);
    logs();
    let Some(claimed) = claim(&paths, scripted) else {
        // Handed over to the running a1pa: an end on purpose, never a failed start.
        std::process::exit(0);
    };
    match claimed {
        Claimed::Now(instance) => {
            let Some(ready) = start(paths, instance, started) else {
                std::process::exit(1);
            };
            Application::new()
                .with_assets(alpaa_ui::Assets)
                .run(move |cx: &mut App| {
                    alpaa_ui::init(cx);
                    actions::bind(cx);
                    open_workspace(ready, started, None, cx);
                });
        }
        Claimed::Later(knocking) => wait_then_open(paths, knocking, started),
    }
    // A start that failed past the claim (the engine, the window) ends as a failure: a version
    // on trial that cannot start is never taken for a second launch.
    if START_FAILED.load(std::sync::atomic::Ordering::SeqCst) {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scripted_run_never_hands_over_nor_touches_the_users_data() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dir(dir.path());
        let instance::Claim::First(running) = instance::claim(&paths.data) else {
            panic!("the first launch runs");
        };
        // A launch on that folder hands over, and the running one comes to the front: never a
        // scripted one, which does not run there (never a second engine), nor knocks.
        assert!(claim(&paths, true).is_none());
        drop(running);
        // A folder of its own: it hosts it, so a terminal started there is its client.
        assert!(matches!(claim(&paths, true), Some(Claimed::Now(Some(_)))));
        let throwaway = data_paths(None, true);
        assert!(throwaway.data.starts_with(std::env::temp_dir()));
        assert_ne!(throwaway.data, Paths::detect().data, "never the user's own");
        let given = dir.path().to_string_lossy().into_owned();
        assert_eq!(data_paths(Some(&given), true).data, paths.data);
    }
}
