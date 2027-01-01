//! a1pa: the window, the engine behind it, the theme.

// A window app: no console opens beside it (debug builds keep theirs, for the logs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod appearance;
mod background;
mod badge;
mod bench_panel;
mod browser_panel;
mod clear;
mod cli_agent_view;
mod clock;
mod composer;
mod connect;
mod dictation;
mod edges;
mod export;
mod family;
mod frames;
mod fresh;
mod git_panel;
mod guard;
mod hooks;
mod import_pick;
mod instance;
mod joining;
mod list_moves;
mod machine;
mod made_theme;
mod meter;
mod model;
mod notify;
mod opening;
mod palette;
mod phone;
mod phone_code;
mod progress_panel;
mod providers;
mod quitting;
mod requests_panel;
mod restart;
mod screen;
mod script;
mod settings;
mod side_chat;
mod spend;
mod strings;
mod subagent_limits;
mod thread;
mod trash;
mod typing;
mod user_keys;
mod waiting;
mod worklist_panel;
mod workspace;

#[cfg(test)]
mod theme_values;

use std::path::Path;
use std::time::Instant;

use alpaa_engine::config::Paths;
use gpui::{App, Application};

pub use appearance::{cycle_theme, set_language, set_theme};
use opening::{open_workspace, start};
use waiting::{START_FAILED, wait_then_open};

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
        instance::Claim::Moved => {
            if let Some(moved) = alpaa_engine::moving::moved(&paths.data) {
                alpaa_engine::moving::show(&moved);
            }
            None
        }
        instance::Claim::Alone => Some(Claimed::Now(None)),
        instance::Claim::Busy(knocking) => Some(Claimed::Later(knocking)),
    }
}

fn main() {
    // A private-desktop CLI launcher: no window, engine or reads of the user's data.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::bench::ARG)
    {
        std::process::exit(alpaa_engine::bench::launch());
    }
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
    // Run by a1pa itself as the watchdog of its CLIs (Windows): no window, no engine.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::guard::ARG)
    {
        std::process::exit(alpaa_engine::guard::watchdog());
    }
    // Run by a1pa itself as the keeper of a command an agent left running: no window, no engine.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::longrun::keeper::ARG)
    {
        std::process::exit(alpaa_engine::longrun::keeper::main());
    }
    alpaa_engine::longrun::serve();
    // The CLIs this run starts get the watchdog.
    alpaa_engine::bench::serve();
    alpaa_engine::guard::serve();
    // Started by the command line when no engine ran: a1pa's background mode, hosting with no
    // window until its sign, a second launch or the Dock opens one (`opening`). On trial as the
    // window is: a version that does not start goes back to the one before from there too.
    let background = std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == alpaa_engine::command_line::hosted::BACKGROUND);
    // SAFETY: first in `main`, before any thread is started: whether this run is a new version
    // on trial (`versions`).
    unsafe { alpaa_engine::versions::begin() };
    let started = Instant::now();
    // Warnings to the data folder, the rest in memory; a debug build's console shows them all.
    let logs = || {
        let paths = match background {
            true => alpaa_engine::command_line::hosted::paths(),
            false => data_paths(std::env::var("A1PA_DATA").ok().as_deref(), scripted()),
        };
        alpaa_engine::logs::install(&paths.data, cfg!(debug_assertions));
    };
    // A new version on trial is watched, and the one before comes back if it does not start:
    // before anything else of this version that could fail.
    if let Some(code) = alpaa_engine::versions::watch(alpaa_engine::versions::Front::Window, &logs)
    {
        std::process::exit(code);
    }
    if background {
        std::process::exit(opening::background_main());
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
            let app = Application::new().with_assets(alpaa_ui::Assets);
            // The Dock's icon clicked with no window open (macOS): the window comes back.
            app.on_reopen(background::dock_clicked);
            app.run(move |cx: &mut App| {
                alpaa_ui::init(cx);
                actions::bind(cx);
                open_workspace(ready, started, None, cx);
            });
        }
        Claimed::Later(knocking) => wait_then_open(paths, knocking, started),
    }
    quitting::finish_after_loop();
    // "Restart" on a newer version: the program again, now that this process let its folder go.
    restart::relaunch_if_asked();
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
        // The temporary folder in its long form, as the data folder is (`long_path`).
        let temp = alpaa_engine::long_path::long(&std::env::temp_dir());
        assert!(throwaway.data.starts_with(&temp));
        assert_ne!(throwaway.data, Paths::detect().data, "never the user's own");
        let given = dir.path().to_string_lossy().into_owned();
        assert_eq!(data_paths(Some(&given), true).data, paths.data);
    }
}
