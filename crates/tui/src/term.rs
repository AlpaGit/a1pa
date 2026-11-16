//! The terminal, taken at start and always given back as it was: on quit, on an error, on a
//! panic. The keys are read on a thread of their own, so the screen never waits on them.

use std::collections::VecDeque;
use std::io::{self, Stdout, Write};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::mpsc::Sender;
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use crossterm::cursor::Show;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::port::Msg;
use crate::replies::Replies;
use crate::theme::Rgb;

pub type Term = Terminal<CrosstermBackend<Stdout>>;

/// Keys closer than this to the one before are typed by a paste, not by a hand.
const BURST: Duration = Duration::from_millis(4);
/// How long the terminal is given to answer the color query, where nothing tells the end of its
/// answer (it answers in a few ms).
const ANSWER: Duration = Duration::from_millis(150);

/// The colors were asked again (`ask_again`): the keys' thread looks for the answer.
static ASKED_AGAIN: AtomicBool = AtomicBool::new(false);

/// The terminal answered crossterm's attributes query at start: the end of the color answers
/// can be told by it there.
static ATTRIBUTES_ANSWER: AtomicBool = AtomicBool::new(false);

/// The terminal tells Shift+Enter from Enter (kitty's protocol): its flags were pushed.
static ENHANCED: AtomicBool = AtomicBool::new(false);

/// The terminal said at start it has the keyboard protocol: taken back from an editor
/// (`take_back`), its flags are pushed again.
static PROTOCOL: AtomicBool = AtomicBool::new(false);

/// The keys' thread is asked to stop reading (an editor run in the terminal takes the keys),
/// and says it stopped.
static PAUSE: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
/// The screen ended, but its host may keep a private bench alive without reading any keys.
static STOP: AtomicBool = AtomicBool::new(false);

/// How long the keys' thread waits for a key before it looks whether it is asked to stop (a
/// few wakes a second on an idle terminal, a pause heard within a moment).
const LOOK: Duration = Duration::from_millis(200);

/// The thread that draws: a panic there takes the process down.
static MAIN: OnceLock<ThreadId> = OnceLock::new();

/// On the alternate screen, the mouse held (the full screen); else in the terminal's own
/// scrollback (`inline`).
static FULL: AtomicBool = AtomicBool::new(false);

/// In the terminal's own scrollback: the rows from the foot's first one up to the cursor, plus
/// one (0: no foot drawn), so that giving the terminal back takes the foot off it.
static FOOT: AtomicU16 = AtomicU16::new(0);

/// Takes the terminal: raw keys, pastes as one piece, focus changes; for the full screen (not
/// `inline`), the alternate screen and the mouse's wheel and clicks.
///
/// A panic on the drawing thread gives the terminal back before it is told (the caller saves
/// the drafts as it unwinds). One on another thread (a task the engine's runtime catches, the
/// search's waiter) leaves the screen as it is: the app goes on, and the panic goes to the log,
/// never over the screen.
pub fn take(inline: bool) -> io::Result<Term> {
    let _ = MAIN.set(std::thread::current().id());
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if MAIN.get() == Some(&std::thread::current().id()) {
            give_back();
            previous(info);
        } else {
            // In the log at once, as the app's own hook writes it (never over the screen).
            alpaa_engine::logs::panicked(info);
        }
    }));
    enable_raw_mode()?;
    let mut out = io::stdout();
    if inline {
        // Asked of the terminal at once (and its escape sequences turned on where it needs
        // telling): the cursor drawn by a1pa from now on.
        let _ = execute!(out, crossterm::cursor::Hide);
    } else if let Err(e) = full(&mut out) {
        give_back();
        return Err(e);
    }
    request_paste_and_focus(&mut out);
    crate::tab::keep_title(&mut out);
    let protocol = crossterm::terminal::supports_keyboard_enhancement();
    ATTRIBUTES_ANSWER.store(protocol.is_ok(), Ordering::Relaxed);
    PROTOCOL.store(matches!(protocol, Ok(true)), Ordering::Relaxed);
    enhance(&mut out);
    match Terminal::new(CrosstermBackend::new(out)) {
        Ok(t) => Ok(t),
        Err(e) => {
            give_back();
            Err(e)
        }
    }
}

/// Shift+Enter told from Enter, where the terminal said it can.
fn enhance(out: &mut Stdout) {
    if PROTOCOL.load(Ordering::Relaxed)
        && execute!(
            out,
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )
        .is_ok()
    {
        ENHANCED.store(true, Ordering::Relaxed);
    }
}

/// Lends the terminal to an editor (`own_editor`): the keys' thread stops reading, the keyboard
/// protocol, the mouse and the alternate screen go, the cursor shows. Raw mode stays: an editor
/// in the terminal sets its own and gives it back, and a Ctrl+C typed while an editor in a window
/// is open is a key, never a signal that would end a1pa.
pub fn lend() {
    pause_input();
    let mut out = io::stdout();
    // The tab as it was while the editor holds the terminal (told again once it is back).
    crate::tab::give_back(&mut out);
    if ENHANCED.swap(false, Ordering::Relaxed) {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    if FULL.swap(false, Ordering::Relaxed) {
        let _ = execute!(out, DisableMouseCapture, LeaveAlternateScreen);
    }
    let _ = execute!(out, Show);
}

/// Takes the terminal back from an editor (`lend`), as `take` took it: what was typed in it
/// meanwhile (for an editor in a window) is dropped, never sent or run as a key here. The caller
/// draws the screen anew.
pub fn take_back(inline: bool) -> io::Result<()> {
    // Read here, the keys' thread being paused: a few events at most.
    for _ in 0..4096 {
        if !matches!(event::poll(Duration::ZERO), Ok(true)) || event::read().is_err() {
            break;
        }
    }
    // Raw again where an editor left it cooked (Windows sets the console's mode each time; elsewhere
    // the mode set at start stands, and the one before it stays the one given back at quit).
    let raw = enable_raw_mode();
    let mut out = io::stdout();
    let screen = match inline {
        true => execute!(out, crossterm::cursor::Hide),
        false => full(&mut out),
    };
    request_paste_and_focus(&mut out);
    crate::tab::keep_title(&mut out);
    enhance(&mut out);
    resume_input();
    raw.and(screen)
}

/// Stops the keys' thread reading, for an editor run in the terminal (it takes the keys):
/// waits until it stopped, a second at most (the log says if it did not). `resume_input`
/// starts it again.
fn pause_input() {
    PAUSE.store(true, Ordering::SeqCst);
    let end = Instant::now() + 5 * LOOK;
    while !PAUSED.load(Ordering::SeqCst) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    if !PAUSED.load(Ordering::SeqCst) {
        tracing::warn!("the keys' thread did not stop reading when requested");
    }
}

/// Permanently releases the input reader before a terminal host waits for its bench to close.
pub fn stop_input() {
    STOP.store(true, Ordering::SeqCst);
    pause_input();
}

/// The keys' thread reads again (`pause_input`).
fn resume_input() {
    PAUSE.store(false, Ordering::SeqCst);
}

/// The alternate screen and the mouse: the full screen.
fn full(out: &mut Stdout) -> io::Result<()> {
    execute!(out, EnterAlternateScreen)?;
    FULL.store(true, Ordering::Relaxed);
    // On its own: a terminal that lacks it still runs.
    let _ = execute!(out, EnableMouseCapture);
    Ok(())
}

/// From the terminal's own scrollback to the full screen (the foot taken off already).
pub fn to_full() -> io::Result<Term> {
    let mut out = io::stdout();
    full(&mut out)?;
    Terminal::new(CrosstermBackend::new(out))
}

/// From the full screen back to the terminal's own scrollback, where the shell was.
pub fn to_inline() {
    let mut out = io::stdout();
    if FULL.swap(false, Ordering::Relaxed) {
        let _ = execute!(out, DisableMouseCapture, LeaveAlternateScreen);
    }
}

/// Where the foot stands in the terminal's own scrollback (`inline::Writer`): rows from its
/// first one to the cursor, None once it is taken off.
pub(crate) fn foot_at(at: Option<u16>) {
    FOOT.store(at.map_or(0, |a| a.saturating_add(1)), Ordering::Relaxed);
}

/// Gives the terminal back as it was. Safe to call more than once.
pub fn give_back() {
    let mut out = io::stdout();
    // The tab as it was: no progress, its title before.
    crate::tab::give_back(&mut out);
    // In the terminal's own scrollback, the foot goes: the shell's prompt follows the thread.
    if let Some(up) = FOOT.swap(0, Ordering::Relaxed).checked_sub(1) {
        use crossterm::cursor::{MoveToColumn, MoveUp};
        use crossterm::terminal::{Clear, ClearType};
        if up > 0 {
            let _ = execute!(out, MoveUp(up));
        }
        let _ = execute!(out, MoveToColumn(0), Clear(ClearType::FromCursorDown));
    }
    if ENHANCED.swap(false, Ordering::Relaxed) {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    #[cfg(not(windows))]
    let _ = execute!(
        out,
        crossterm::event::DisableFocusChange,
        crossterm::event::DisableBracketedPaste
    );
    if FULL.swap(false, Ordering::Relaxed) {
        let _ = execute!(out, DisableMouseCapture, LeaveAlternateScreen);
    }
    let _ = execute!(out, Show);
    let _ = disable_raw_mode();
}

/// Pastes in one piece and focus changes, asked of the terminal with escape sequences. Not on
/// Windows: the console's input is read as key records there, where the terminal's answers
/// (`ESC [200~`, `ESC [I`) would come back as typed keys (an Escape would stop a turn, the rest
/// would land in the composer). Focus records come on their own there, and a paste typed key by
/// key is told apart by its burst (`read_input`).
#[cfg(not(windows))]
fn request_paste_and_focus(out: &mut Stdout) {
    let _ = execute!(out, crossterm::event::EnableBracketedPaste);
    let _ = execute!(out, crossterm::event::EnableFocusChange);
}

#[cfg(windows)]
fn request_paste_and_focus(_out: &mut Stdout) {}

/// Reads the terminal's input on a thread of its own, for as long as the screen listens.
///
/// A terminal that types a paste key by key (the Windows console) sends its line breaks as
/// Enter: an Enter that comes in a burst of keys is a line break of the paste, never a send.
///
/// `asked`: what the color query at start left (`query_colors`): the keys typed meanwhile,
/// first, and the filter that takes the terminal's answers out of the keys, read on where the
/// query stopped (an answer cut at its deadline is still taken out). The colors told later (a
/// late answer, or one to `ask_again`) come to the screen as `Msg::Colors`.
pub fn read_input(tx: Sender<Msg>, asked: Asked) {
    let spawned = std::thread::Builder::new()
        .name("a1pa-input".into())
        .spawn(move || {
            // However this thread ends, the screen hears of it: without keys, it saves and quits.
            let _gone = Gone(tx.clone());
            let Asked {
                mut replies, typed, ..
            } = asked;
            // Filtered already, to go to the screen; and read ahead, still to filter.
            let mut ready: VecDeque<Event> = typed.into();
            let mut ahead: VecDeque<Event> = VecDeque::new();
            let mut last_key: Option<Instant> = None;
            loop {
                if STOP.load(Ordering::SeqCst) {
                    PAUSED.store(true, Ordering::SeqCst);
                    return;
                }
                let Some(ev) = ready.pop_front() else {
                    let ev = match ahead.pop_front() {
                        Some(ev) => ev,
                        // Asked to stop (an editor holds the keys): nothing read until asked
                        // again.
                        None if PAUSE.load(Ordering::SeqCst) => {
                            PAUSED.store(true, Ordering::SeqCst);
                            while PAUSE.load(Ordering::SeqCst) {
                                if STOP.load(Ordering::SeqCst) {
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(20));
                            }
                            PAUSED.store(false, Ordering::SeqCst);
                            continue;
                        }
                        // Waited for a while at most, to look whether it is asked to stop.
                        None => match event::poll(LOOK) {
                            Ok(false) => continue,
                            Ok(true) => match event::read() {
                                Ok(ev) => ev,
                                // Input gone (the terminal closed): nothing more will come.
                                Err(_) => return,
                            },
                            Err(_) => return,
                        },
                    };
                    if ASKED_AGAIN.swap(false, Ordering::Relaxed) {
                        replies.asked(Instant::now());
                    }
                    ready.extend(replies.feed(ev, Instant::now()));
                    // An Escape with nothing right behind it is the user's.
                    if replies.holds_escape()
                        && ahead.is_empty()
                        && !matches!(event::poll(BURST), Ok(true))
                    {
                        ready.extend(replies.flush());
                    }
                    if let Some(colors) = replies.colors()
                        && tx.send(Msg::Colors(colors)).is_err()
                    {
                        return;
                    }
                    continue;
                };
                let ev = match ev {
                    Event::Key(k) if k.kind != KeyEventKind::Release => {
                        let now = Instant::now();
                        let burst = last_key.is_some_and(|t| now.duration_since(t) < BURST);
                        last_key = Some(now);
                        if plain_enter(&k) && (burst || keys_follow(&ready, &mut ahead)) {
                            Event::Paste("\n".to_string())
                        } else {
                            Event::Key(k)
                        }
                    }
                    other => other,
                };
                if tx.send(Msg::Term(ev)).is_err() {
                    return;
                }
            }
        });
    if let Err(e) = spawned {
        tracing::error!("reading the terminal's keys: {e}");
    }
}

/// What the color query at start leaves: the colors told, the keys typed meanwhile (for the
/// keys' thread: nothing typed is lost), and the filter, which reads on.
pub struct Asked {
    /// Background first.
    pub colors: Option<(Rgb, Rgb)>,
    typed: Vec<Event>,
    replies: Replies,
}

impl Asked {
    /// Nothing asked: every key is the user's.
    pub fn nothing() -> Self {
        Self {
            colors: None,
            typed: Vec::new(),
            replies: Replies::default(),
        }
    }
}

/// The questions: text color, then background (OSC 10 and 11).
const COLORS: &str = "\x1b]10;?\x07\x1b]11;?\x07";
/// The attributes: every terminal answers them, after what was asked before.
const ATTRIBUTES: &str = "\x1b[c";

/// Asks the terminal its text and background colors, once it is taken and before the keys'
/// thread starts, and reads what comes until it answered, for a moment at most.
///
/// The end is told by the attributes asked after the colors (every terminal answers them, in
/// order): on Windows their answer comes as keys, read here; elsewhere crossterm reads it
/// itself as it asks whether the terminal has the keyboard protocol, and what came before it
/// is then waiting.
pub fn query_colors() -> Asked {
    let mut asked = Asked::nothing();
    let windows = cfg!(windows);
    let question = if windows {
        format!("{COLORS}{ATTRIBUTES}")
    } else {
        COLORS.to_string()
    };
    let mut out = io::stdout();
    if write!(out, "{question}").and_then(|_| out.flush()).is_err() {
        return asked;
    }
    let start = Instant::now();
    asked.replies.asked(start);
    let deadline = if !windows && ATTRIBUTES_ANSWER.load(Ordering::Relaxed) {
        let _ = crossterm::terminal::supports_keyboard_enhancement();
        Instant::now()
    } else {
        start + ANSWER
    };
    let Asked { replies, typed, .. } = &mut asked;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if !matches!(event::poll(left), Ok(true)) {
            break;
        }
        let Ok(ev) = event::read() else {
            break;
        };
        typed.extend(replies.feed(ev, Instant::now()));
        // An Escape with nothing right behind it is the user's.
        if replies.holds_escape() && !matches!(event::poll(BURST), Ok(true)) {
            typed.extend(replies.flush());
        }
        if replies.answered() && replies.idle() {
            break;
        }
    }
    asked.colors = asked.replies.colors();
    asked
}

/// Asks the colors again, once the keys' thread runs (the terminal back in focus: they may have
/// changed meanwhile): the answer comes as `Msg::Colors`.
pub fn ask_again(out: &mut impl Write) {
    ASKED_AGAIN.store(true, Ordering::Relaxed);
    let _ = write!(out, "{COLORS}").and_then(|_| out.flush());
}

/// Puts `text` on the terminal's own clipboard (OSC 52), where the terminal takes it: the
/// clipboard of the machine it runs on, over SSH too. A terminal that does not ignores it.
pub fn copy(out: &mut impl Write, text: &str) {
    if let Some(seq) = alpaa_engine::clip::osc52(text) {
        let _ = out.write_all(seq.as_bytes()).and_then(|_| out.flush());
    }
}

/// Tells the screen the input is gone, when dropped.
struct Gone(Sender<Msg>);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = self.0.send(Msg::InputGone);
    }
}

fn plain_enter(k: &KeyEvent) -> bool {
    k.code == KeyCode::Enter && k.modifiers.is_empty()
}

/// Whether more keys are already waiting: filtered, or read ahead into `ahead`.
fn keys_follow(ready: &VecDeque<Event>, ahead: &mut VecDeque<Event>) -> bool {
    let key = |e: &Event| matches!(e, Event::Key(k) if k.kind != KeyEventKind::Release);
    if ready.iter().any(key) {
        return true;
    }
    while ahead.len() < 4096 && matches!(event::poll(Duration::ZERO), Ok(true)) {
        match event::read() {
            Ok(ev) => ahead.push_back(ev),
            Err(_) => break,
        }
    }
    ahead.iter().any(key)
}
