//! a1pa keeps working with its window closed (`alpaa_engine::background`). Closing the window
//! while a turn works or waits to ask again, a queue waits, a wake-up or a scheduled task will
//! run, or a phone is paired hides it instead: the engine goes on hosting (the terminal and the
//! phone still reach it, the CLIs it runs live on), and a sign in the notification area says what
//! keeps it (its tooltip, and a balloon the first time in a run), with "Open a1pa" (a click on it
//! does the same, as does starting a1pa again or a notification's click) and "Quit". Once nothing
//! keeps it, the process ends by itself, as closing would have done. With nothing to keep it,
//! with no sign the system takes, or with no way for a second launch to reach it, closing quits
//! as it always did. Quitting (the sign's menu, Ctrl+Q, the palette) quits for real. A capture or
//! a script never puts a sign in the system: the line goes to the script's log.

#[cfg(windows)]
mod sign_windows;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use alpaa_engine::Engine;
use alpaa_engine::background::Background;
use gpui::{AnyWindowHandle, App, Global, Window};

/// How often, while the window is hidden, what keeps a1pa is looked at again.
const WATCH: Duration = Duration::from_secs(2);

/// The user asked to quit: the window closes whatever keeps a1pa working.
static QUITTING: AtomicBool = AtomicBool::new(false);
/// The window is hidden, a1pa working behind it.
static AWAY: AtomicBool = AtomicBool::new(false);
/// How many times the window was hidden: a watcher left from an earlier time (the window shown
/// and hidden again within one look) ends, and only one says what keeps a1pa.
static HIDDEN: AtomicU64 = AtomicU64::new(0);
/// The window is coming back (the sign's Open, a second launch, a notification's click) before
/// the app heard it: the watcher never quits under it.
static OPENING: AtomicBool = AtomicBool::new(false);
/// A second launch reaches this window (`instance` served): without that, a hidden a1pa would
/// meet a second engine on its data folder instead.
static REACHABLE: AtomicBool = AtomicBool::new(false);
/// The balloon that says where a1pa went was shown in this run.
static TOLD: AtomicBool = AtomicBool::new(false);

/// What the sign asks of the app.
// Copy: a word, sent across a channel.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Open,
    Quit,
}

/// Whether the window that asks to close hides instead: something keeps a1pa working, a second
/// launch can reach it, the user did not ask to quit, and this platform shows a sign.
pub fn hides(quitting: bool, keeps: bool, reachable: bool) -> bool {
    !quitting && keeps && reachable && sign::can_show()
}

/// What the watcher does at one look, while the window is hidden.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// The window is back, or another watcher took over: this one ends.
    Stop,
    /// Nothing keeps a1pa any more: it quits, as closing would have.
    Quit,
    /// The sign says what keeps a1pa now.
    Say(Background),
    Nothing,
}

/// One look of the watcher: `current`, whether it watches the latest hiding; `opening`, whether
/// the window is coming back; `now`, what keeps a1pa; `said`, what the sign says.
pub fn step(
    away: bool,
    current: bool,
    opening: bool,
    now: impl FnOnce() -> Background,
    said: Background,
) -> Step {
    if !away || !current || opening {
        return Step::Stop;
    }
    let now = now();
    if !now.any() {
        Step::Quit
    } else if now != said {
        Step::Say(now)
    } else {
        Step::Nothing
    }
}

/// The window asks to close: true lets it close, and a1pa quit with it; false: it was hidden,
/// a1pa working behind it.
pub fn closing(engine: &Arc<Engine>, window: &mut Window, cx: &mut App) -> bool {
    let keeps = engine.background();
    let reachable = REACHABLE.load(Ordering::SeqCst);
    if !hides(QUITTING.load(Ordering::SeqCst), keeps.any(), reachable) {
        return true;
    }
    let line = keeps.line();
    let first = (!TOLD.load(Ordering::SeqCst)).then(|| {
        use alpaa_engine::background::said;
        // Allocated: the balloon's two lines, once in a run.
        (
            said::bg_first_title().to_string(),
            said::bg_first_body().replace("{what}", &line),
        )
    });
    let told = first.is_some();
    // No sign the system takes: no hiding, closing quits as it always did.
    if !sign::show(window, &line, first) {
        return true;
    }
    if told {
        TOLD.store(true, Ordering::SeqCst);
    }
    // Nothing listens on with no window to show it.
    if let Some(mic) = cx.try_global::<Microphone>() {
        // Shared: the entity's handle, to update it past this borrow.
        let mic = mic.0.clone();
        mic.update(cx, |d, cx| d.cancel(cx));
    }
    OPENING.store(false, Ordering::SeqCst);
    AWAY.store(true, Ordering::SeqCst);
    sign::hide_window(window);
    let time = HIDDEN.fetch_add(1, Ordering::SeqCst) + 1;
    // Shared: the watcher outlives this call, on the app's executor.
    watch(Arc::clone(engine), keeps, time, cx);
    false
}

/// While the window is hidden (the `time`-th time): the sign says what keeps a1pa now (`said`:
/// what it says already), and once nothing does, a1pa quits as closing would have.
fn watch(engine: Arc<Engine>, said: Background, time: u64, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut said = said;
        loop {
            cx.background_executor().timer(WATCH).await;
            let opening = OPENING.load(Ordering::SeqCst) || sign::window_shown();
            match step(
                AWAY.load(Ordering::SeqCst),
                HIDDEN.load(Ordering::SeqCst) == time,
                opening,
                || engine.background(),
                said,
            ) {
                Step::Stop => return,
                Step::Quit => {
                    let _ = cx.update(quit);
                    return;
                }
                Step::Say(now) => {
                    sign::update(&now.line());
                    said = now;
                }
                Step::Nothing => {}
            }
        }
    })
    .detach();
}

/// The window is coming back, before the app heard it (`OPENING`).
pub fn opening() {
    OPENING.store(true, Ordering::SeqCst);
}

/// A second launch reaches this window from now on (its instance is served).
pub fn reachable() {
    REACHABLE.store(true, Ordering::SeqCst);
}

/// Whether the window is hidden, a1pa working behind it.
pub fn away() -> bool {
    AWAY.load(Ordering::SeqCst)
}

/// The window shown again (the sign's Open, a notification's click), on the conversation it
/// showed: the sign goes. Never activated from here (no key pressed for it): whoever shows it
/// brings it forward.
pub fn reopen(window: &mut Window) {
    OPENING.store(false, Ordering::SeqCst);
    if AWAY.swap(false, Ordering::SeqCst) {
        sign::remove();
        sign::show_window(window);
    }
}

/// A second launch asked for this window: shown again, and brought to the front as it always
/// was (never in a capture or a script).
pub fn come_forward(window: &mut Window) {
    reopen(window);
    if !crate::notify::scripted() {
        window.activate_window();
    }
}

/// Quits for real, whatever keeps a1pa working: the sign, if shown, goes before the app does.
pub fn quit(cx: &mut App) {
    QUITTING.store(true, Ordering::SeqCst);
    if AWAY.swap(false, Ordering::SeqCst) {
        sign::remove_now();
    }
    cx.quit();
}

/// Asks the window to close as the user does (a script's `close:`): the same path as its close
/// button.
pub fn ask_close(window: &Window) {
    sign::ask_close(window);
}

/// The dictation's state, so that closing the window stops the microphone (`Model` sets it).
pub struct Microphone(pub gpui::Entity<crate::dictation::Dictating>);

impl Global for Microphone {}

/// Hears what the sign asks, for `window`, from the start.
pub fn listen(window: AnyWindowHandle, cx: &mut App) {
    let Some(mut asked) = sign::asked() else {
        return;
    };
    cx.spawn(async move |cx| {
        while let Some(ask) = asked.recv().await {
            match ask {
                Asked::Open => {
                    let _ = window.update(cx, |_, window, _| reopen(window));
                }
                Asked::Quit => {
                    let _ = cx.update(quit);
                    return;
                }
            }
        }
    })
    .detach();
}

/// The sign of each platform. In a capture or a script, none reaches the system: what it would
/// say goes to the script's log, and the window is only hidden from the screen of no one.
mod sign {
    use gpui::Window;
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::Asked;

    #[cfg(windows)]
    use super::sign_windows as os;

    /// Whether this platform shows a sign: the window hides behind one only there.
    pub(super) fn can_show() -> bool {
        // TEMP: macOS (its Dock and `on_reopen`) and Linux (a StatusNotifierItem over D-Bus,
        // through `zbus`, already in the tree with GPUI on Linux) keep closing as quitting
        // (waits on: a Mac to try the Dock's way, and a Linux desktop to try the item on).
        cfg!(windows)
    }

    /// The sign shows `line` (and `first`, a balloon, once): whether the system took it.
    pub(super) fn show(window: &Window, line: &str, first: Option<(String, String)>) -> bool {
        if crate::notify::scripted() {
            // Allocated: the script's log line, once per sign shown.
            crate::notify::logged(&format!("background: {line}"));
            return true;
        }
        #[cfg(windows)]
        return os::show(window, line, first);
        #[cfg(not(windows))]
        {
            let _ = (window, line, first);
            false
        }
    }

    pub(super) fn update(line: &str) {
        if crate::notify::scripted() {
            // Allocated: as above, once per change of what keeps a1pa.
            crate::notify::logged(&format!("background: {line}"));
            return;
        }
        #[cfg(windows)]
        os::update(line);
        #[cfg(not(windows))]
        let _ = line;
    }

    pub(super) fn remove() {
        if crate::notify::scripted() {
            crate::notify::logged("background: gone");
        } else {
            #[cfg(windows)]
            os::remove();
        }
    }

    pub(super) fn remove_now() {
        if crate::notify::scripted() {
            crate::notify::logged("background: gone");
        } else {
            #[cfg(windows)]
            os::remove_now();
        }
    }

    pub(super) fn ask_close(window: &Window) {
        #[cfg(windows)]
        os::ask_close(window);
        #[cfg(not(windows))]
        let _ = window;
    }

    pub(super) fn hide_window(window: &Window) {
        #[cfg(windows)]
        os::set_shown(window, false);
        #[cfg(not(windows))]
        let _ = window;
    }

    pub(super) fn show_window(window: &Window) {
        #[cfg(windows)]
        os::set_shown(window, true);
        #[cfg(not(windows))]
        let _ = window;
    }

    pub(super) fn window_shown() -> bool {
        #[cfg(windows)]
        return os::window_shown();
        #[cfg(not(windows))]
        false
    }

    pub(super) fn asked() -> Option<UnboundedReceiver<Asked>> {
        #[cfg(windows)]
        return os::asked();
        #[cfg(not(windows))]
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Closing hides only while something keeps a1pa, a second launch can reach it, and the user
    /// did not ask to quit; hidden, the watcher says what changed, quits once nothing keeps a1pa,
    /// and ends when the window comes back or a newer hiding took over.
    #[test]
    fn closing_hides_while_work_goes_on_and_quits_once_it_ends() {
        let work = Background {
            working: 1,
            ..Default::default()
        };
        assert_eq!(hides(false, true, true), cfg!(windows), "with work");
        assert!(!hides(false, false, true), "without work: closing quits");
        assert!(!hides(true, true, true), "quitting for real");
        assert!(
            !hides(false, true, false),
            "a second launch could not reach it"
        );

        let wake = Background {
            wakes: 1,
            ..Default::default()
        };
        assert_eq!(step(true, true, false, || work, work), Step::Nothing);
        assert_eq!(step(true, true, false, || wake, work), Step::Say(wake));
        assert_eq!(
            step(true, true, false, Background::default, wake),
            Step::Quit,
            "nothing left: quits"
        );
        let never = || -> Background { unreachable!("not looked at") };
        assert_eq!(
            step(false, true, false, never, work),
            Step::Stop,
            "reopened"
        );
        assert_eq!(
            step(true, false, false, never, work),
            Step::Stop,
            "a newer one"
        );
        assert_eq!(
            step(true, true, true, never, work),
            Step::Stop,
            "coming back: never quits under the user"
        );
    }
}
