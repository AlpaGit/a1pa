//! A terminal's answers to what is asked of it (its colors, its attributes) come back as typed
//! keys: on Windows an Escape then each character of `] 11 ; rgb:…`, elsewhere an Alt+`]` then
//! the characters. They are told apart from what the user types and taken out, so that none
//! ever reaches the composer, nor stops a turn as an Escape would. What turns out not to be an
//! answer goes on as it was typed: nothing the user types is lost.

use std::time::{Duration, Instant};

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::theme::Rgb;

/// Longest color answer read: past it, what came was not one.
const LONGEST: usize = 512;
/// Longest attributes answer read (`ESC [ ? 61 ; 6 ; 7 ; 22 ; 23 ; 24 ; 28 ; 32 ; 42 c`).
const LONGEST_CSI: usize = 64;
/// How long after a question its answers are still looked for (a slow link, a busy terminal).
pub const LATE: Duration = Duration::from_secs(3);

#[derive(Default)]
enum State {
    #[default]
    Idle,
    /// An Escape, held until what follows says whether an answer starts.
    Escape,
    /// In an answer that ends with BEL or `ESC \` (a color).
    Osc,
    /// An Escape inside such an answer: `\` ends it.
    OscEscape,
    /// In an answer that ends with a letter (the terminal's attributes).
    Csi,
}

/// Answers taken out of the keys, and what they said.
pub struct Replies {
    state: State,
    /// The keys of the answer being read: given back as typed if it turns out not to be one.
    held: Vec<Event>,
    /// The answer being read, as text.
    answer: String,
    /// An Alt+`]` starts an answer: where the input is read as bytes, `ESC ]` reads so. Not on
    /// Windows, where answers come as an Escape then `]`, and where AltGr+`]` (how many layouts
    /// type `]`, French among them) reads as Ctrl+Alt+`]`.
    alt_bracket: bool,
    /// Until when answers are looked for; none: nothing was asked.
    until: Option<Instant>,
    /// What the color answers said since the last question, as read (`ESC ] 11 ; rgb:… BEL`).
    text: String,
    /// The answer to the attributes query came (it comes after the others).
    attributes: bool,
}

impl Default for Replies {
    fn default() -> Self {
        Self::with_alt_bracket(!cfg!(windows))
    }
}

impl Replies {
    fn with_alt_bracket(alt_bracket: bool) -> Self {
        Self {
            state: State::Idle,
            held: Vec::new(),
            answer: String::new(),
            alt_bracket,
            until: None,
            text: String::new(),
            attributes: false,
        }
    }

    /// Something was asked of the terminal at `now`: its answers are looked for, for a while.
    pub fn asked(&mut self, now: Instant) {
        self.until = Some(now + LATE);
        self.text.clear();
        self.attributes = false;
    }

    /// One event in, at `now`; out come the user's events, in the order they were typed.
    pub fn feed(&mut self, ev: Event, now: Instant) -> Vec<Event> {
        // Long after the question, nothing is looked for any more: everything is the user's.
        if self.idle() && self.until.is_none_or(|t| now > t) {
            return vec![ev];
        }
        let k = match ev {
            Event::Key(k) if k.kind != KeyEventKind::Release => k,
            // A key let go inside an answer goes with it (and back with it, if it was none).
            Event::Key(_) if !self.idle() => {
                self.held.push(ev);
                return Vec::new();
            }
            // A paste, the mouse, a resize: the user's, after an Escape typed before it.
            other => {
                let mut out = if matches!(self.state, State::Escape) {
                    self.give_back()
                } else {
                    Vec::new()
                };
                out.push(other);
                return out;
            }
        };
        match self.state {
            State::Idle => {
                if k.code == KeyCode::Esc && k.modifiers.is_empty() {
                    self.state = State::Escape;
                } else if self.alt_bracket
                    && k.code == KeyCode::Char(']')
                    && k.modifiers == KeyModifiers::ALT
                {
                    self.answer.push_str("\x1b]");
                    self.state = State::Osc;
                } else {
                    return vec![ev];
                }
                self.held.push(ev);
                Vec::new()
            }
            // The answer's own characters may carry modifiers: the console types them with the
            // keys of the user's layout (AltGr for `]` in French).
            State::Escape => match k.code {
                KeyCode::Char(']') => self.go_on(ev, "\x1b]", State::Osc),
                KeyCode::Char('[') => self.go_on(ev, "\x1b[", State::Csi),
                _ => self.not_one(ev, now),
            },
            State::Osc => {
                if k.code == KeyCode::Esc {
                    return self.go_on(ev, "", State::OscEscape);
                }
                if bell(&k) {
                    self.answer.push('\x07');
                    self.end();
                    return Vec::new();
                }
                // `ESC \` read as Alt+`\`.
                if k.code == KeyCode::Char('\\') && k.modifiers == KeyModifiers::ALT {
                    self.answer.push_str("\x1b\\");
                    self.end();
                    return Vec::new();
                }
                match printable(&k) {
                    Some(c) if self.answer.len() < LONGEST => {
                        self.answer.push(c);
                        self.held.push(ev);
                        Vec::new()
                    }
                    _ => self.not_one(ev, now),
                }
            }
            State::OscEscape => {
                if k.code == KeyCode::Char('\\') {
                    self.answer.push_str("\x1b\\");
                    self.end();
                    return Vec::new();
                }
                // An Escape without `\`: the answer ended before it, and it starts what follows.
                let esc = self.held.pop();
                self.end();
                if let Some(esc) = esc {
                    self.held.push(esc);
                    self.state = State::Escape;
                }
                self.feed(ev, now)
            }
            State::Csi => match printable(&k) {
                Some(c @ '@'..='~') if c != '[' => {
                    self.attributes |= c == 'c';
                    self.end();
                    Vec::new()
                }
                Some(c @ ' '..='?') if self.answer.len() < LONGEST_CSI => {
                    self.answer.push(c);
                    self.held.push(ev);
                    Vec::new()
                }
                _ => self.not_one(ev, now),
            },
        }
    }

    /// The key goes on in an answer, as `then`.
    fn go_on(&mut self, ev: Event, text: &str, then: State) -> Vec<Event> {
        self.answer.push_str(text);
        self.held.push(ev);
        self.state = then;
        Vec::new()
    }

    /// What was held is no answer: it goes back as typed, then the key that said so.
    fn not_one(&mut self, ev: Event, now: Instant) -> Vec<Event> {
        let mut out = self.give_back();
        out.extend(self.feed(ev, now));
        out
    }

    /// An answer read to its end: a color's is kept.
    fn end(&mut self) {
        if self.answer.starts_with("\x1b]") {
            self.text.push_str(&self.answer);
        }
        self.answer.clear();
        self.held.clear();
        self.state = State::Idle;
    }

    /// Back to idle, with what was held.
    fn give_back(&mut self) -> Vec<Event> {
        self.state = State::Idle;
        self.answer.clear();
        std::mem::take(&mut self.held)
    }

    /// Whether an Escape is held, waiting for what follows it.
    pub fn holds_escape(&self) -> bool {
        matches!(self.state, State::Escape)
    }

    /// Nothing followed the Escape held: it is the user's.
    pub fn flush(&mut self) -> Vec<Event> {
        if self.holds_escape() {
            self.give_back()
        } else {
            Vec::new()
        }
    }

    /// Whether no answer is being read.
    pub fn idle(&self) -> bool {
        matches!(self.state, State::Idle)
    }

    /// Whether the terminal said all it was asked: both colors, or its attributes (which come
    /// last, from a terminal that does not tell its colors too).
    pub fn answered(&self) -> bool {
        let (fg, bg) = crate::look::answered(&self.text);
        (fg.is_some() && bg.is_some()) || self.attributes
    }

    /// The colors answered, background first, once both came: taken, so that each answer is
    /// told once.
    pub fn colors(&mut self) -> Option<(Rgb, Rgb)> {
        if !self.idle() {
            return None;
        }
        let (fg, bg) = crate::look::answered(&self.text);
        let both = bg.zip(fg)?;
        self.text.clear();
        Some(both)
    }
}

/// BEL, as the console types it (Ctrl+G) or as itself.
fn bell(k: &KeyEvent) -> bool {
    match k.code {
        KeyCode::Char('g') => {
            k.modifiers.contains(KeyModifiers::CONTROL) && !k.modifiers.contains(KeyModifiers::ALT)
        }
        KeyCode::Char('\x07') => true,
        _ => false,
    }
}

/// A key of an answer as its character: answers are printable ASCII only.
fn printable(k: &KeyEvent) -> Option<char> {
    match k.code {
        KeyCode::Char(c) if (' '..='~').contains(&c) => Some(c),
        _ => None,
    }
}

#[cfg(test)]
#[path = "replies_tests.rs"]
mod tests;
