//! a1pa keeps working with its window closed (`alpaa_engine::background`). Closing the window
//! while a turn works or waits to ask again, a queue waits, a wake-up or a scheduled task will
//! run, or a phone is paired hides it instead: the engine goes on hosting (the terminal and the
//! phone still reach it, the CLIs it runs live on), and a sign says what keeps it, with "Open
//! a1pa" (a click on it does the same, as does starting a1pa again or a notification's click) and
//! "Quit". The sign is each system's own: the notification area's icon on Windows (its tooltip,
//! and a balloon the first time in a run), the tray's StatusNotifierItem on Linux (the window
//! unmapped on X11, minimized on Wayland), the Dock on macOS (the app hidden). Once nothing keeps
//! it, the process ends by itself, as closing would have done. With nothing to keep it, with no
//! sign the system takes, or with no way for a second launch to reach it, closing quits as it
//! always did. Quitting (the sign's menu, Ctrl+Q, the palette) quits for real. A capture or a
//! script never puts a sign in the system (the line goes to the script's log), unless it asks
//! for the real one (`A1PA_NOTIFY_REAL`, as the notifications do).

// Built everywhere (every build checks it), used on macOS and where no sign of its own exists.
#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
mod dock;
#[cfg(target_os = "linux")]
mod sign_linux;
#[cfg(windows)]
mod sign_windows;

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use alpaa_engine::Engine;
use alpaa_engine::background::Background;
use gpui::{AnyWindowHandle, App, Global, Window};

use crate::actions::OpenA1pa;

/// How often, while the window is hidden, what keeps a1pa is looked at again.
const WATCH: Duration = Duration::from_secs(2);

/// The user asked to quit: the window closes whatever keeps a1pa working.
static QUITTING: AtomicBool = AtomicBool::new(false);
/// a1pa quit by itself: nothing kept it once its window was away, or its window could not
/// open. Every other quit is the user's (Quit from the keys, the palette, the sign, the Dock or
/// the system's own menu), which the clients of its host are told (`instance::close`).
static BY_ITSELF: AtomicBool = AtomicBool::new(false);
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
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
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
/// the window is coming back; `now`, what keeps a1pa; `said`, what the sign says; `quiet`, how
/// long nothing has kept a1pa at the looks before; `grace`, how long it stays once nothing does
/// (none for a window closed by the user, a minute for the command line's host).
pub fn step(
    away: bool,
    current: bool,
    opening: bool,
    now: impl FnOnce() -> Background,
    said: Background,
    quiet: Duration,
    grace: Duration,
) -> Step {
    if !away || !current || opening {
        return Step::Stop;
    }
    let now = now();
    if !now.any() && quiet >= grace {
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
        // Where the sign is: by the clock on Windows, in the desktop's bar on Linux.
        let body = match cfg!(target_os = "linux") {
            true => said::bg_first_body_tray(),
            false => said::bg_first_body(),
        };
        // Allocated: the balloon's two lines, once in a run.
        (
            said::bg_first_title().to_string(),
            body.replace("{what}", &line),
        )
    });
    let told = first.is_some();
    // No sign the system takes: no hiding, closing quits as it always did.
    if !sign::show(Some(window), &line, first, cx) {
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
    sign::set_shown(window, false, cx);
    let time = HIDDEN.fetch_add(1, Ordering::SeqCst) + 1;
    // Shared: the watcher outlives this call, on the app's executor.
    watch(Arc::clone(engine), keeps, time, Duration::ZERO, true, cx);
    false
}

/// a1pa's background mode, started by the command line with no window
/// (`alpaa_engine::command_line::hosted`): the sign says what keeps a1pa (or that it stays ready
/// for the command line), and once nothing has kept it for `hosted::GRACE`, a1pa quits. With no
/// sign the system takes, a1pa still hosts for the command (a second launch opens its window),
/// and quits the same way.
pub fn away_from_start(engine: &Arc<Engine>, cx: &mut App) {
    let grace = alpaa_engine::command_line::hosted::GRACE;
    let keeps = engine.background();
    let seen = sign::show(None, &said_line(keeps), None, cx);
    if !seen {
        tracing::info!("background: the command line's host shows no sign on this desktop");
    }
    AWAY.store(true, Ordering::SeqCst);
    let time = HIDDEN.fetch_add(1, Ordering::SeqCst) + 1;
    // Shared: the watcher outlives this call, on the app's executor.
    watch(Arc::clone(engine), keeps, time, grace, seen, cx);
}

/// What keeps a1pa working, as a process no one sees counts it (`seen` false: no sign): never a
/// paired phone, a wake-up or a task days away, which would keep it for ever with no way to quit
/// it (the next a1pa takes them, as the screenless host leaves them).
fn counted(now: Background, seen: bool) -> Background {
    match seen {
        true => now,
        false => Background {
            wakes: 0,
            tasks: 0,
            phones: false,
            ..now
        },
    }
}

/// What the sign says for `keeps`: while nothing keeps a1pa (the command line's minute), that it
/// stays ready for the command line.
fn said_line(keeps: Background) -> String {
    match keeps.any() {
        true => keeps.line(),
        // Allocated: the line, once per change of what keeps a1pa.
        false => alpaa_engine::background::said::bg_command_line().to_string(),
    }
}

/// While the window is hidden (the `time`-th time): the sign says what keeps a1pa now (`said`:
/// what it says already), and once nothing has kept it for `grace`, a1pa quits as closing would
/// have; with no sign (`seen` false), what only a seen process waits for keeps nothing.
fn watch(
    engine: Arc<Engine>,
    said: Background,
    time: u64,
    grace: Duration,
    seen: bool,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        let mut said = said;
        let mut busy = Instant::now();
        loop {
            cx.background_executor().timer(WATCH).await;
            let opening = OPENING.load(Ordering::SeqCst) || sign::window_shown();
            let quiet = busy.elapsed();
            match step(
                AWAY.load(Ordering::SeqCst),
                HIDDEN.load(Ordering::SeqCst) == time,
                opening,
                || {
                    let now = counted(engine.background(), seen);
                    if now.any() {
                        busy = Instant::now();
                    }
                    now
                },
                said,
                quiet,
                grace,
            ) {
                Step::Stop => return,
                Step::Quit => {
                    let _ = cx.update(quit_by_itself);
                    return;
                }
                Step::Say(now) => {
                    let _ = cx.update(|cx| sign::update(&said_line(now), cx));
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
/// showed: the sign goes. On Windows never activated from here (no key pressed for it): whoever
/// shows it brings it forward; elsewhere, showing it brings it forward (the system's own way).
pub fn reopen(window: &mut Window, cx: &mut App) {
    OPENING.store(false, Ordering::SeqCst);
    if !away() {
        return;
    }
    sign::set_shown(window, true, cx);
    // Where showing is only a request the system may refuse (Wayland), the sign stays until the
    // window is active again (`back_in_front`): never a hidden window with no sign.
    if !sign::stays_until_active(cx) {
        AWAY.store(false, Ordering::SeqCst);
        sign::remove(cx);
    }
}

/// The window became active again while a1pa worked behind it, by a way of the system's (Cmd+Tab
/// to the hidden app, a minimized window restored from the taskbar): it is back, its sign gone.
pub fn back_in_front(cx: &mut App) {
    if away() {
        OPENING.store(false, Ordering::SeqCst);
        AWAY.store(false, Ordering::SeqCst);
        sign::remove(cx);
    }
}

/// A second launch asked for this window: shown again, and brought to the front as it always
/// was (never in a capture or a script).
pub fn come_forward(window: &mut Window, cx: &mut App) {
    reopen(window, cx);
    // Shown whatever the state said: a window left hidden by a failed showing comes back too.
    sign::set_shown(window, true, cx);
    if !crate::notify::scripted() {
        window.activate_window();
    }
}

/// a1pa quits by itself (`BY_ITSELF`).
pub fn quit_by_itself(cx: &mut App) {
    BY_ITSELF.store(true, Ordering::SeqCst);
    quit(cx);
}

/// Whether the user quit on purpose: any quit a1pa did not make by itself (`BY_ITSELF`).
pub fn quit_by_user() -> bool {
    !BY_ITSELF.load(Ordering::SeqCst)
}

/// Quits for real, whatever keeps a1pa working: the sign, if shown, goes before the app does.
pub fn quit(cx: &mut App) {
    QUITTING.store(true, Ordering::SeqCst);
    if AWAY.swap(false, Ordering::SeqCst) {
        sign::remove_now();
    }
    cx.quit();
}

/// The window closed for good (closing quits as it always did): on macOS, where GPUI keeps an app
/// with no window at all, a1pa quits with it, once the close is over (Windows and Linux quit on
/// their own when the last window goes).
pub fn closed(cx: &mut App) {
    if cfg!(target_os = "macos") && cx.windows().is_empty() {
        cx.defer(quit_by_itself);
    }
}

/// The Dock's "Open a1pa", or its icon clicked with no window open (macOS): the window comes
/// back if it was hidden, or opens if a1pa ran with none.
pub fn dock_clicked(cx: &mut App) {
    opening();
    let Some(window) = main_window(cx) else {
        return;
    };
    let _ = window.update(cx, |_, window, cx| reopen(window, cx));
}

/// Asks the window to close as the user does (a script's `close:`): the same path as its close
/// button.
pub fn ask_close(window: &Window, cx: &mut App) {
    sign::ask_close(window, cx);
}

/// The dictation's state, so that closing the window stops the microphone (`Model` sets it).
pub struct Microphone(pub gpui::Entity<crate::dictation::Dictating>);

impl Global for Microphone {}

/// Opens the window of a run that has none yet (the command line's background mode).
type Opener = Rc<dyn Fn(&mut App) -> Option<AnyWindowHandle>>;

/// The window a1pa works behind: the sign's Open, a second launch and the Dock bring this one
/// back; with none yet, the opener makes it.
#[derive(Default)]
struct Main {
    window: Option<AnyWindowHandle>,
    open: Option<Opener>,
}

impl Global for Main {}

/// The run's window opened: the one brought back from now on.
pub fn set_window(window: AnyWindowHandle, cx: &mut App) {
    cx.default_global::<Main>().window = Some(window);
}

/// How the window opens, for a run started with none.
pub fn set_opener(open: impl Fn(&mut App) -> Option<AnyWindowHandle> + 'static, cx: &mut App) {
    // Shared: the global and each opening hold the one opener, on the app's thread.
    cx.default_global::<Main>().open = Some(Rc::new(open));
}

/// The run's window, opened first if a1pa ran with none (its sign gone once it shows). None: it
/// could not open.
pub fn main_window(cx: &mut App) -> Option<AnyWindowHandle> {
    let main = cx.try_global::<Main>()?;
    if let Some(window) = main.window {
        return Some(window);
    }
    // Shared: called past the global's borrow.
    let open = main.open.as_ref().map(Rc::clone)?;
    let Some(window) = open(cx) else {
        // Not opened: the watcher goes on, and a1pa still ends once nothing keeps it.
        OPENING.store(false, Ordering::SeqCst);
        return None;
    };
    // A window just opened is shown, wherever a system would only ask (Wayland): its sign goes.
    OPENING.store(false, Ordering::SeqCst);
    if AWAY.swap(false, Ordering::SeqCst) {
        sign::remove(cx);
    }
    Some(window)
}

/// Hears what the sign asks, from the start.
pub fn listen(cx: &mut App) {
    // The Dock's "Open a1pa" (macOS): heard wherever the focus is, the window hidden or not.
    cx.on_action(|_: &OpenA1pa, cx| dock_clicked(cx));
    let Some(mut asked) = sign::asked() else {
        return;
    };
    cx.spawn(async move |cx| {
        while let Some(ask) = asked.recv().await {
            match ask {
                Asked::Open => {
                    let _ = cx.update(|cx| {
                        if let Some(window) = main_window(cx) {
                            let _ = window.update(cx, |_, window, cx| reopen(window, cx));
                        }
                    });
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

mod sign;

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
        assert_eq!(
            hides(false, true, true),
            cfg!(any(windows, target_os = "linux", target_os = "macos")),
            "with work"
        );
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
        assert_eq!(
            step(
                true,
                true,
                false,
                || work,
                work,
                Duration::ZERO,
                Duration::ZERO
            ),
            Step::Nothing
        );
        assert_eq!(
            step(
                true,
                true,
                false,
                || wake,
                work,
                Duration::ZERO,
                Duration::ZERO
            ),
            Step::Say(wake)
        );
        assert_eq!(
            step(
                true,
                true,
                false,
                Background::default,
                wake,
                Duration::ZERO,
                Duration::ZERO
            ),
            Step::Quit,
            "nothing left: quits"
        );
        let never = || -> Background { unreachable!("not looked at") };
        assert_eq!(
            step(
                false,
                true,
                false,
                never,
                work,
                Duration::ZERO,
                Duration::ZERO
            ),
            Step::Stop,
            "reopened"
        );
        assert_eq!(
            step(
                true,
                false,
                false,
                never,
                work,
                Duration::ZERO,
                Duration::ZERO
            ),
            Step::Stop,
            "a newer one"
        );
        assert_eq!(
            step(
                true,
                true,
                true,
                never,
                work,
                Duration::ZERO,
                Duration::ZERO
            ),
            Step::Stop,
            "coming back: never quits under the user"
        );
        // The command line's host: nothing keeps it, but it stays its minute, saying so.
        let minute = Duration::from_secs(60);
        let idle = Background::default();
        let quiet = Duration::from_secs(30);
        assert_eq!(
            step(true, true, false, Background::default, work, quiet, minute),
            Step::Say(idle)
        );
        assert_eq!(
            step(true, true, false, Background::default, idle, quiet, minute),
            Step::Nothing
        );
        assert_eq!(
            step(true, true, false, Background::default, idle, minute, minute),
            Step::Quit
        );
    }
}
