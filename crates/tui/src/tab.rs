//! The terminal's tab: its title says the conversation shown ("a1pa : title"); where the terminal
//! draws it, a progress in the tab says a turn at work or the agent waiting for the user's answer
//! (OSC 9;4); and while the terminal is not in focus, a notification of the terminal calls the
//! user back as the window's do (OSC 9, `alpaa_engine::notify`), never for a step of a turn. The
//! title and the progress are given back as they were at quit (`term::give_back`), and while an
//! editor holds the terminal (`term::lend`).

use std::io::{self, Stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::texts;

/// What the tab's progress says.
// Copy: a tag, compared and passed by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Off,
    /// A turn at work: a progress with no end known.
    Working,
    /// The agent waits for the user's answer (an approval, a question, a goal blocked): paused.
    Waiting,
}

/// How a terminal draws OSC 9;4.
// Copy: a tag, read by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draws {
    /// It does not (or is not known to): nothing is told.
    No,
    /// It keeps what it was told (Windows Terminal, ConEmu).
    Keeps,
    /// It drops a progress it has not heard of for a while (Ghostty, after about 15 s): told
    /// again every few seconds while it shows.
    Fades,
}

/// How often a progress shown is told again to a terminal that drops it (`Draws::Fades`), well
/// within its 15 s.
const REFRESH: Duration = Duration::from_secs(5);

/// The longest title told, in characters: a tab shows far less.
const TITLE_CHARS: usize = 80;

/// The progress's sequence (OSC 9;4): hidden, indeterminate, or paused at its end (a paused
/// state needs a value; full says nothing is left to wait for but the user).
pub fn progress_seq(p: Progress) -> &'static str {
    match p {
        Progress::Off => "\x1b]9;4;0;0\x07",
        Progress::Working => "\x1b]9;4;3;0\x07",
        Progress::Waiting => "\x1b]9;4;4;100\x07",
    }
}

/// The title's sequence (OSC 0): "a1pa : title", or "a1pa" alone without a titled conversation.
/// A control character of the title (a sequence of its own) becomes a space, and a long title
/// is cut. Allocated: the sequence.
pub fn title_seq(title: Option<&str>) -> String {
    let shown = match title.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => texts::tab_title().replace("{title}", &plain(t, TITLE_CHARS)),
        None => "a1pa".to_string(),
    };
    format!("\x1b]0;{shown}\x07")
}

/// A notification of the terminal (OSC 9): what happened, then the conversation's title, so
/// that it never starts with a number and a semicolon (another sequence's shape). Allocated:
/// the sequence.
pub fn notification_seq(said: &str, title: &str) -> String {
    let text = texts::tab_call()
        .replace("{said}", &plain(said, usize::MAX))
        .replace("{title}", &plain(title, TITLE_CHARS));
    format!("\x1b]9;{text}\x07")
}

/// `s` with each control character as a space, `most` characters at most. Allocated: the text.
fn plain(s: &str, most: usize) -> String {
    s.chars()
        .take(most)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// How this terminal draws OSC 9;4 in its tab, as those that document it announce themselves:
/// Windows Terminal and ConEmu (by their variables, unless another terminal says it is the one,
/// having inherited them), Ghostty from 1.2. Never inside tmux or screen; never elsewhere:
/// a terminal that reads OSC 9 as a notification (an older iTerm2, WezTerm's stable release, an
/// older Ghostty) would show it as one.
pub fn draws_progress(env: impl Fn(&str) -> Option<String>) -> Draws {
    let var = |k: &str| env(k).map(|v| v.trim().to_ascii_lowercase());
    if multiplexed(&var) {
        return Draws::No;
    }
    let program = var("TERM_PROGRAM").unwrap_or_default();
    let version = var("TERM_PROGRAM_VERSION").unwrap_or_default();
    match program.as_str() {
        "ghostty" if at_least(&version, (1, 2)) => Draws::Fades,
        "" if var("WT_SESSION").is_some() || var("ConEmuPID").is_some() => Draws::Keeps,
        _ => Draws::No,
    }
}

/// Whether a version such as "1.2.3" is at least `(major, minor)`.
fn at_least(version: &str, (major, minor): (u32, u32)) -> bool {
    let mut parts = version.split(['.', '-', '+']).map(|p| p.parse::<u32>());
    match (parts.next(), parts.next()) {
        (Some(Ok(a)), Some(Ok(b))) => (a, b) >= (major, minor),
        (Some(Ok(a)), _) => a > major,
        _ => false,
    }
}

/// Whether this terminal shows OSC 9 as a notification of the system, as those that document it
/// announce themselves (iTerm2, Ghostty, kitty, WezTerm). Never inside tmux or screen.
pub fn shows_notifications(env: impl Fn(&str) -> Option<String>) -> bool {
    let var = |k: &str| env(k).map(|v| v.trim().to_ascii_lowercase());
    if multiplexed(&var) {
        return false;
    }
    let program = var("TERM_PROGRAM").unwrap_or_default();
    var("KITTY_WINDOW_ID").is_some()
        || ["iterm.app", "wezterm", "ghostty"].contains(&program.as_str())
}

/// Inside tmux, screen or zellij: what the terminal outside announced says nothing of the
/// multiplexer.
fn multiplexed(var: &impl Fn(&str) -> Option<String>) -> bool {
    let term = var("TERM").unwrap_or_default();
    var("TMUX").is_some()
        || var("STY").is_some()
        || var("ZELLIJ").is_some()
        || term.starts_with("screen")
        || term.starts_with("tmux")
}

/// A title was told to the tab: the one before comes back at quit (Windows: the console's).
#[cfg(windows)]
static TITLED: AtomicBool = AtomicBool::new(false);
/// A progress shows in the tab: taken off at quit.
static PROGRESSED: AtomicBool = AtomicBool::new(false);
/// The title before was pushed on the terminal's stack of titles (not on Windows, where the
/// console keeps it, `console_title`).
static PUSHED: AtomicBool = AtomicBool::new(false);

/// The tab's title as it is, kept for the quit: pushed on the terminal's stack of titles
/// (XTWINOPS 22; a terminal that ignores it keeps a1pa's title after it), or on Windows read
/// from the console, once.
pub(crate) fn keep_title(out: &mut Stdout) {
    #[cfg(windows)]
    {
        let _ = out;
        console_title::keep();
    }
    #[cfg(not(windows))]
    if write!(out, "\x1b[22;0t").and_then(|_| out.flush()).is_ok() {
        PUSHED.store(true, Ordering::Relaxed);
    }
}

/// Tells the tab `seq` (its title, its progress, a notification), noting what is to be given
/// back at quit.
fn tell(seq: &str, titled: bool, progressing: bool) {
    if !seq.is_empty() {
        let mut out = io::stdout();
        let _ = out.write_all(seq.as_bytes()).and_then(|_| out.flush());
    }
    #[cfg(windows)]
    TITLED.store(titled, Ordering::Relaxed);
    #[cfg(not(windows))]
    let _ = titled;
    PROGRESSED.store(progressing, Ordering::Relaxed);
}

/// The title the console had before a1pa told its own, given back at quit (Windows: the
/// console keeps one title, which Windows Terminal shows in its tab).
#[cfg(windows)]
mod console_title {
    use std::sync::Mutex;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleTitleW(title: *mut u16, size: u32) -> u32;
        fn GetConsoleOriginalTitleW(title: *mut u16, size: u32) -> u32;
        fn SetConsoleTitleW(title: *const u16) -> i32;
    }

    /// The title read at start, ending with its 0; empty (just the 0) when nobody had set one
    /// (the console's own, which Windows Terminal replaces with its profile's name).
    static KEPT: Mutex<Option<Vec<u16>>> = Mutex::new(None);

    /// A title as the console has it, ending with its 0: `get` writes it into the buffer.
    fn read(get: unsafe extern "system" fn(*mut u16, u32) -> u32) -> Option<Vec<u16>> {
        // Allocated once per read: room for a long title (the call says 0 when it does not fit).
        let mut buf = vec![0u16; 4096];
        // SAFETY: `buf` is valid for writes of its length in u16 units, which is the size
        // passed; the call writes at most that many and returns how many it wrote.
        let n = unsafe { get(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        buf.truncate(n);
        buf.push(0);
        buf.shrink_to_fit();
        Some(buf)
    }

    pub fn keep() {
        let Ok(mut kept) = KEPT.lock() else {
            return;
        };
        if kept.is_some() {
            return;
        }
        let now = read(GetConsoleTitleW);
        let original = read(GetConsoleOriginalTitleW);
        // Nobody set a title: given back empty, the terminal shows its own again (Windows
        // Terminal its profile's name, rather than the shell's path).
        *kept = match (now, original) {
            (Some(now), Some(original)) if now == original => Some(vec![0]),
            (now, _) => now,
        };
    }

    /// Run by the panic hook too: never waits on the lock.
    pub fn give_back() {
        let Ok(kept) = KEPT.try_lock() else {
            return;
        };
        if let Some(title) = kept.as_ref() {
            // SAFETY: `title` ends with a 0 (`keep`), a valid null-terminated wide string that
            // lives through the call.
            unsafe { SetConsoleTitleW(title.as_ptr()) };
        }
    }
}

/// The tab as it was before a1pa (the terminal given back, or lent to an editor): no progress,
/// its title before.
pub(crate) fn give_back(out: &mut Stdout) {
    if PROGRESSED.swap(false, Ordering::Relaxed) {
        let _ = write!(out, "{}", progress_seq(Progress::Off));
    }
    if PUSHED.swap(false, Ordering::Relaxed) {
        let _ = write!(out, "\x1b[23;0t");
    }
    #[cfg(windows)]
    if TITLED.swap(false, Ordering::Relaxed) {
        console_title::give_back();
    }
}

/// What was last told to the tab, so that only a change is told again.
#[derive(Debug)]
pub struct Tab {
    /// How the terminal draws a progress in its tab.
    draws: Draws,
    /// The terminal shows its notifications (`shows_notifications`).
    calls: bool,
    /// The title last told, as given (and the language it was told in): its sequence is built
    /// again only when it changes.
    title: Option<(Option<String>, alpaa_engine::lang::Lang)>,
    progress: Progress,
    /// When a progress was last told.
    told: Option<Instant>,
}

impl Tab {
    pub fn new(draws: Draws, calls: bool) -> Tab {
        Tab {
            draws,
            calls,
            title: None,
            progress: Progress::Off,
            told: None,
        }
    }

    /// Whether the terminal shows notifications: the moments that call the user back are
    /// kept only then (`App::term_calls`).
    pub fn calls(&self) -> bool {
        self.calls
    }

    /// The sequences that tell the tab what changed since the last frame (empty: nothing): the
    /// title, and the progress where the terminal draws it (told again every few seconds to a
    /// terminal that drops it). Allocated: a sequence when something changed.
    pub fn update(&mut self, title: Option<&str>, progress: Progress, now: Instant) -> String {
        let mut out = String::new();
        let lang = alpaa_engine::lang::current();
        let same = self
            .title
            .as_ref()
            .is_some_and(|(t, l)| t.as_deref() == title && *l == lang);
        if !same {
            out.push_str(&title_seq(title));
            // Owned: the title as given, compared at the next frame.
            self.title = Some((title.map(str::to_string), lang));
        }
        let progress = match self.draws {
            Draws::No => Progress::Off,
            _ => progress,
        };
        let due = self.draws == Draws::Fades
            && progress != Progress::Off
            && self
                .told
                .is_none_or(|t| now.saturating_duration_since(t) >= REFRESH);
        if progress != self.progress || due {
            out.push_str(progress_seq(progress));
            self.progress = progress;
            self.told = (progress != Progress::Off).then_some(now);
        }
        out
    }

    /// Tells the tab what this frame says of `app`: the conversation shown, a turn at work or
    /// waiting for the user, and each moment due that calls the user back, where the terminal
    /// shows its notifications.
    pub fn frame<P: crate::port::Port>(&mut self, app: &mut crate::app::App<P>, now: Instant) {
        let (title, progress) = app.tab();
        let mut said = self.update(title, progress, now);
        for (what, of) in app.calls_due(now) {
            if self.calls {
                said.push_str(&notification_seq(what, &of));
            }
        }
        tell(&said, self.title.is_some(), self.progress != Progress::Off);
    }

    /// How long until the progress shown is told again (None: none is due).
    pub fn refresh_in(&self, now: Instant) -> Option<Duration> {
        (self.draws == Draws::Fades)
            .then_some(self.told)
            .flatten()
            .map(|t| REFRESH.saturating_sub(now.saturating_duration_since(t)))
    }

    /// The terminal was lent for a while (an editor ran in it): everything is told again.
    pub fn forget(&mut self) {
        self.title = None;
        self.progress = Progress::Off;
        self.told = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn the_tab_says_the_conversation_and_what_works_once_per_change() {
        crate::view::tests::in_english(|| {
            let title = Some("Plan\x1b de migration");
            let mut tab = Tab::new(Draws::Fades, false);
            let t0 = Instant::now();
            let out = tab.update(title, Progress::Off, t0);
            assert!(out.starts_with("\x1b]0;a1pa"), "{out:?}");
            assert!(out.contains("Plan  de migration\x07"), "{out:?}");
            assert_eq!(tab.update(title, Progress::Off, t0), "");
            // At work: indeterminate, told again a while later while it lasts; waiting, paused.
            assert_eq!(tab.update(title, Progress::Working, t0), "\x1b]9;4;3;0\x07");
            let soon = t0 + Duration::from_secs(1);
            assert_eq!(tab.update(title, Progress::Working, soon), "");
            assert_eq!(tab.refresh_in(soon), Some(REFRESH - Duration::from_secs(1)));
            let later = t0 + REFRESH;
            assert_eq!(
                tab.update(title, Progress::Working, later),
                "\x1b]9;4;3;0\x07"
            );
            assert_eq!(
                tab.update(title, Progress::Waiting, later),
                "\x1b]9;4;4;100\x07"
            );
            assert_eq!(
                tab.update(None, Progress::Off, later),
                "\x1b]0;a1pa\x07\x1b]9;4;0;0\x07"
            );
            // A terminal that keeps it hears it once; one that draws none hears none.
            let mut kept = Tab::new(Draws::Keeps, false);
            assert_eq!(
                kept.update(None, Progress::Working, t0),
                "\x1b]0;a1pa\x07\x1b]9;4;3;0\x07"
            );
            assert_eq!(kept.update(None, Progress::Working, later), "");
            assert_eq!(kept.refresh_in(t0), None);
            let mut none = Tab::new(Draws::No, false);
            assert_eq!(none.update(None, Progress::Working, t0), "\x1b]0;a1pa\x07");
        });
    }

    #[test]
    fn only_the_terminals_that_say_so_get_a_progress_or_a_notification() {
        assert_eq!(draws_progress(env(&[("WT_SESSION", "x")])), Draws::Keeps);
        assert_eq!(
            draws_progress(env(&[("WT_SESSION", "x"), ("TERM_PROGRAM", "WezTerm")])),
            Draws::No,
            "another terminal started from Windows Terminal"
        );
        assert_eq!(
            draws_progress(env(&[
                ("TERM_PROGRAM", "ghostty"),
                ("TERM_PROGRAM_VERSION", "1.2.3")
            ])),
            Draws::Fades
        );
        assert_eq!(
            draws_progress(env(&[
                ("TERM_PROGRAM", "ghostty"),
                ("TERM_PROGRAM_VERSION", "1.1.3")
            ])),
            Draws::No
        );
        assert_eq!(
            draws_progress(env(&[("WT_SESSION", "x"), ("TMUX", "/t")])),
            Draws::No
        );
        assert!(shows_notifications(env(&[("TERM_PROGRAM", "iTerm.app")])));
        assert!(shows_notifications(env(&[("KITTY_WINDOW_ID", "1")])));
        assert!(!shows_notifications(env(&[("WT_SESSION", "x")])));
        assert!(!shows_notifications(env(&[
            ("TERM_PROGRAM", "ghostty"),
            ("ZELLIJ", "0")
        ])));
        // What happened first: a title that starts with a number never makes another sequence.
        let seq = notification_seq("Reply finished", "4; done\x07");
        assert!(seq.starts_with("\x1b]9;Reply finished"), "{seq:?}");
        assert_eq!(seq.matches('\x07').count(), 1);
    }
}
