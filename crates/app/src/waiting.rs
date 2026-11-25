//! A second launch while the running a1pa does not answer: its window shows at once, calm, and
//! becomes the workspace once this run hosts the folder, or closes when the running window comes
//! to the front.

use std::sync::Arc;
use std::time::Instant;

use alpaa_engine::config::Paths;
use gpui::{AnyWindowHandle, App, AppContext, Application};

use crate::appearance::{theme_mode, window_options};
use crate::{actions, edges, instance, joining, made_theme, open_workspace, screen, start};

/// Set when this run's engine or window could not start, read once the app's loop ends.
pub(crate) static START_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// The running a1pa does not answer: the window shows at once, in the settings' theme and
/// language, with a calm line; it becomes the workspace once this run hosts the folder, or
/// closes when the running window comes to the front.
pub(crate) fn wait_then_open(
    paths: Paths,
    knocking: alpaa_engine::host::Knocking,
    started: Instant,
) {
    // The settings file is small, read once before the window (as the engine reads it).
    let config = alpaa_engine::config::Config::load(&paths.config);
    alpaa_engine::lang::set(alpaa_engine::lang::resolve(config.language));
    let (tx, rx) = tokio::sync::oneshot::channel();
    let held_by_bench = knocking.waiting_for_bench();
    // Only the latest reason matters if the UI was busy while the host changed its answer.
    let (status_tx, mut status_rx) = tokio::sync::watch::channel(held_by_bench);
    // Set when the waiting window closes: an engine is then never started for nothing (the
    // folder, once held, goes with the process).
    let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let gone = Arc::clone(&closed);
    std::thread::spawn(move || {
        let mut last = held_by_bench;
        let ready = match knocking.wait_with_status(move |held| {
            if held != last {
                last = held;
                status_tx.send_replace(held);
            }
        }) {
            alpaa_engine::host::Claim::Host(_)
                if gone.load(std::sync::atomic::Ordering::SeqCst) =>
            {
                None
            }
            alpaa_engine::host::Claim::Host(seat) => {
                let ready = start(paths, Some(instance::First::of(seat)), started);
                if ready.is_none() {
                    START_FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                ready
            }
            // The running window came to the front: this one goes.
            _ => None,
        };
        let _ = tx.send(ready);
    });
    let theme_env = std::env::var("A1PA_THEME").ok();
    let window_env = std::env::var("A1PA_WINDOW").ok();
    Application::new()
        .with_assets(alpaa_ui::Assets)
        .run(move |cx: &mut App| {
            alpaa_ui::init(cx);
            actions::bind(cx);
            // A theme of one's own shows from the first image.
            alpaa_ui::theme::set_maker(made_theme::made, cx);
            alpaa_ui::theme::set_mode(theme_mode(theme_env.as_deref(), &config), cx);
            alpaa_ui::theme::set_text_scale(config.text_scale(), cx);
            let options = window_options(window_env.as_deref(), cx);
            let joining = cx.new(|_| joining::Joining { bench: held_by_bench });
            // The status stream holds only a weak view; finishing the wait releases it.
            let status_view = joining.downgrade();
            let waiting = cx.open_window(options, |window, cx| {
                screen::until_first_frame(window, cx);
                // The waiting window is a real image of this version: its trial passes too.
                screen::trial_on_first_frame(window);
                edges::widen(window);
                // It becomes a1pa's window once the engine is joined: its fields type there.
                crate::typing::hook(window);
                // Closed while it waits: nothing of this run goes on.
                window.on_window_should_close(cx, move |_, cx| {
                    closed.store(true, std::sync::atomic::Ordering::SeqCst);
                    cx.quit();
                    true
                });
                joining
            });
            let waiting: AnyWindowHandle = match waiting {
                Ok(handle) => handle.into(),
                Err(e) => {
                    alpaa_engine::logs::warn_at_once(&format!(
                        "a1pa could not open its window: {e}"
                    ));
                    eprintln!("a1pa could not open its window: {e}");
                    START_FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
                    cx.quit();
                    return;
                }
            };
            cx.spawn(async move |cx| {
                let mut rx = rx;
                let mut statuses = true;
                let ready = loop {
                    tokio::select! {
                        biased;
                        ready = &mut rx => break ready.ok().flatten(),
                        changed = status_rx.changed(), if statuses => {
                            if changed.is_err() {
                                statuses = false;
                                continue;
                            }
                            let bench = *status_rx.borrow_and_update();
                            let _ = status_view.update(cx, |view, cx| { view.bench = bench; cx.notify(); });
                        }
                    }
                };
                let _ = cx.update(|cx| match ready {
                    Some(ready) => open_workspace(ready, started, Some(waiting), cx),
                    None => cx.quit(),
                });
            })
            .detach();
        });
}
