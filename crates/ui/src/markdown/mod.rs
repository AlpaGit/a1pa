//! Markdown rendered into native elements (no webview).
//!
//! A [`Markdown`] entity owns the source and its parsed [`parse::Document`]. Rendering walks the
//! cached model; the source is parsed again only when it changes, and while streaming only from
//! the last top-level block on. Unclosed fences render as code while the answer arrives. Its
//! text can be selected with the pointer, and copied (`select`, `selecting`).

pub mod diagram;
mod found;
pub mod math;
pub mod model;
pub mod parse;
mod render;
pub mod select;
mod selecting;
pub mod tint;

use std::{cell::Cell, collections::HashMap, rc::Rc, time::Duration};

use gpui::{
    App, Bounds, ClipboardItem, Context, FontWeight, IntoElement, Pixels, Point, Render, Task,
    Window,
};

use crate::theme::{ActiveTheme, TextSize};
pub use model::COMMAND_LINK;
use parse::Document;
pub use render::{Commands, LinkWay};
use render::{LinkHandler, Renderer};
pub use select::{
    CopySelection, QuoteSelection, clear_selection, dragging as dragged_selection,
    held as held_selection, selected_text,
};
pub use selecting::drag_on as drag_selection_on;
pub(crate) use selecting::let_go_drag;

/// How long the copy button of a code block shows its check.
const COPIED_FEEDBACK: Duration = Duration::from_millis(1600);

/// How a text's paragraphs are drawn: a reply's ([`Body::REPLY`]), or smaller and quieter for a
/// few words set in a card (a question the agent asks). Three tokens: copied as one.
#[derive(Clone, Copy)]
pub struct Body {
    pub size: TextSize,
    pub weight: FontWeight,
    pub tone: Tone,
}

impl Body {
    /// A reply's: the message size, in the theme's text color.
    pub const REPLY: Body = Body {
        size: TextSize::Lg,
        weight: FontWeight::NORMAL,
        tone: Tone::Text,
    };
}

/// Which of the theme's text colors a text takes, read from the theme each time it is drawn so
/// that a change of theme follows. A tag: copied as one.
#[derive(Clone, Copy)]
pub enum Tone {
    Text,
    Muted,
    Faint,
}

type CopyHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Where words to show stand in a piece of the rendered text: their byte ranges in it (a
/// search's words, matched case and accents aside by whoever gives it).
pub type Highlighter = Rc<dyn Fn(&str) -> Vec<std::ops::Range<usize>>>;

/// Where the first word found is painted: the bounds of the text that holds it, and how far
/// into that text it starts (a share, from 0 to 1). Shared with the element that measures it at
/// paint, on the window's thread.
pub type Found = Rc<Cell<Option<(Bounds<Pixels>, f32)>>>;

pub struct Markdown {
    source: String,
    document: Document,
    on_link: Option<LinkHandler>,
    /// What tells a command it writes in inline code from code (`set_commands`), and the known
    /// ones it writes, read once per document and question (shared with each render).
    commands: Option<Commands>,
    known: Rc<Vec<String>>,
    on_copy: Option<CopyHandler>,
    /// The words shown found, if any, and where the first one was last painted.
    highlight: Option<Highlighter>,
    found: Found,
    /// The code block whose copy button shows "Copied".
    copied: Option<usize>,
    _copied_reset: Option<Task<()>>,
    /// The text selected, if any; the pieces of text the last render drew, which it is read in;
    /// where the reply was last painted, and where the offer to quote it floats (inside it),
    /// with the focus it was offered under: it shows while that focus stays (a dialog opened
    /// above takes the focus, and the offer goes).
    selection: Option<select::Selection>,
    words: Rc<Vec<select::PieceText>>,
    drawn: Rc<Cell<Option<Bounds<Pixels>>>>,
    chip: Option<(Point<Pixels>, Option<gpui::FocusHandle>)>,
    /// Under the selection's end, inside the reply (as `chip`), kept while the selection is:
    /// where a menu opened from the keyboard shows (`selection_end`).
    end: Option<Point<Pixels>>,
    /// Code blocks' colors being read off the window's thread (`tint`), and those read for this
    /// reply, kept with it so that none is asked again while it shows.
    tinting: Option<Task<()>>,
    tints: Rc<HashMap<u64, tint::Tints>>,
    /// How its paragraphs are drawn (`body`).
    body: Body,
}

impl Markdown {
    pub fn new(source: impl Into<String>) -> Self {
        let source = source.into();
        let document = Document::parse(&source);
        Self::with(source, document)
    }

    /// A user's message: its Markdown read and drawn as a reply's, but as typed where a reply's
    /// reading would show something else (`Document::lines`); selected, copied and quoted as a
    /// reply is. As wide as the box it is put in lets it be (a bubble hugs a short message), and
    /// its code blocks on a fill of their own (the bubble is a surface already).
    pub fn message(source: impl Into<String>) -> Self {
        let source = source.into();
        let document = Document::lines(&source);
        Self::with(source, document)
    }

    /// Words shown as they are written, no Markdown read in them, selected, copied and quoted as
    /// a reply's are (a decision the agent asks, in its card): `Document::plain`.
    pub fn plain(source: impl Into<String>) -> Self {
        let source = source.into();
        let document = Document::plain(&source);
        Self::with(source, document)
    }

    /// A file's changed lines, one per line of `source`, the first character of each its sign
    /// (`Document::changes`): drawn as code, selected, copied and quoted as a reply's is, the
    /// signs left out. A text that grows at its end keeps what is selected in it
    /// (`set_source`).
    pub fn changes(source: impl Into<String>) -> Self {
        let source = source.into();
        let document = Document::changes(&source);
        Self::with(source, document)
    }

    fn with(source: String, document: Document) -> Self {
        Self {
            source,
            document,
            on_link: None,
            commands: None,
            known: Rc::default(),
            on_copy: None,
            highlight: None,
            found: Found::default(),
            copied: None,
            _copied_reset: None,
            selection: None,
            words: Rc::default(),
            drawn: Rc::default(),
            chip: None,
            end: None,
            tinting: None,
            tints: Rc::default(),
            body: Body::REPLY,
        }
    }

    /// Draws its paragraphs as `body` says, in place of a reply's.
    pub fn body(mut self, body: Body) -> Self {
        self.body = body;
        self
    }

    /// Where the first word shown found was last painted (window coordinates), and how far into
    /// its text it starts; None before it is painted, or with no word found.
    pub fn found_at(&self) -> Option<(Bounds<Pixels>, f32)> {
        self.found.get()
    }

    /// A command this reply writes in inline code (`/review`) is drawn as a discreet link where
    /// `commands` knows it and the reply has a link handler (`on_link`), whose click it calls
    /// with `COMMAND_LINK` and the command; one it does not know, or with no handler, stays code.
    pub fn set_commands(&mut self, commands: Option<Commands>, cx: &mut Context<Self>) {
        self.commands = commands;
        if self.read_commands() {
            cx.notify();
        }
    }

    /// The known commands this reply writes (`set_commands`), in reading order, each once: what
    /// Enter on it in the thread takes (the last), and its menu offers.
    pub fn known_commands(&self) -> &[String] {
        &self.known
    }

    /// Reads which commands the document writes are known, after a change of the one or the
    /// other: once per change, never while it draws. Whether they changed.
    fn read_commands(&mut self) -> bool {
        let known: Vec<String> = match (&self.commands, &self.on_link) {
            (Some(knows), Some(_)) => {
                // Borrowed, then owned once below: the commands of the document, a few.
                let mut found: Vec<&str> = model::commands_in(&self.document.blocks);
                found.retain(|cmd| knows(cmd));
                let mut once: Vec<String> = Vec::with_capacity(found.len());
                for cmd in found {
                    if !once.iter().any(|c| c == cmd) {
                        // Owned: the list outlives the document's borrow.
                        once.push(cmd.to_string());
                    }
                }
                once
            }
            _ => Vec::new(),
        };
        if *self.known == known {
            return false;
        }
        self.known = Rc::new(known);
        true
    }

    /// Called with the URL of a clicked link and the way the click asks for. By default links
    /// open in the system's browser, either way.
    pub fn on_link(
        mut self,
        handler: impl Fn(&str, LinkWay, &mut Window, &mut App) + 'static,
    ) -> Self {
        // Shared (`Rc`, one thread): each drawing's links hold it, past this borrow.
        self.on_link = Some(Rc::new(handler));
        self
    }

    /// Called with the code of a block when its copy button is pressed. By default the code goes
    /// to the clipboard. The button shows a check either way.
    pub fn on_copy(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(handler));
        self
    }

    /// Shows the words `highlight` finds in the text, or none.
    pub fn set_highlight(&mut self, highlight: Option<Highlighter>, cx: &mut Context<Self>) {
        if self.highlight.is_none() && highlight.is_none() {
            return;
        }
        self.highlight = highlight;
        // Measured again where the new words are painted.
        self.found.set(None);
        cx.notify();
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Replaces the source. When the new source extends the old one (streaming), only the tail
    /// is parsed again.
    pub fn set_source(&mut self, source: impl Into<String>, cx: &mut Context<Self>) {
        let source = source.into();
        if source == self.source {
            return;
        }
        if source.starts_with(&self.source) {
            self.source = source;
            self.document.reparse_tail(&self.source);
            self.read_commands();
        } else {
            self.source = source;
            self.document.reparse(&self.source);
            // Another text: what was selected in the last one is gone.
            self.selection = None;
            self.chip = None;
            self.end = None;
            self.read_commands();
        }
        cx.notify();
    }

    /// Appends streamed text.
    pub fn push_str(&mut self, delta: &str, cx: &mut Context<Self>) {
        if delta.is_empty() {
            return;
        }
        self.source.push_str(delta);
        self.document.reparse_tail(&self.source);
        self.read_commands();
        cx.notify();
    }

    fn copy_code(&mut self, ix: usize, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        match &self.on_copy {
            Some(handler) => handler(code, window, cx),
            None => cx.write_to_clipboard(ClipboardItem::new_string(code.to_owned())),
        }
        self.copied = Some(ix);
        self._copied_reset = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FEEDBACK).await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Render for Markdown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selection = self
            .selection
            .filter(|s| !s.is_empty())
            .map(|s| s.ordered());
        let mut renderer = Renderer::new(
            cx.theme().clone(),
            cx.weak_entity(),
            self.on_link.clone(),
            self.copied,
        )
        // Shared: the known commands, read once per document and question.
        .commands(Rc::clone(&self.known))
        // Shares: the finder, and the cell the painted words are told in.
        .highlight(self.highlight.clone(), Rc::clone(&self.found))
        .select(selection);
        // A message is drawn on its bubble, a surface already: its code on the window's fill.
        if self.document.is_message() {
            renderer = renderer.code_fill(cx.theme().bg_app);
        }
        // A share of the colors this reply has read.
        renderer.tints = Rc::clone(&self.tints);
        let document = renderer.document(&self.document.blocks, self.body);
        // Made once per render, the vectors moved in, not copied: the words the reply keeps,
        // the layouts only this frame's listeners keep.
        let pieces = select::Pieces {
            words: Rc::new(std::mem::take(&mut renderer.words)),
            layouts: Rc::new(std::mem::take(&mut renderer.layouts)),
        };
        self.words = Rc::clone(&pieces.words);
        let missing = std::mem::take(&mut renderer.missing);
        if !missing.is_empty() && self.tinting.is_none() {
            self.tinting = Some(cx.spawn(async move |this, cx| {
                // The colors read, by block: handed back to the reply.
                let read: Vec<(u64, tint::Tints)> = cx
                    .background_executor()
                    .spawn(async move {
                        missing
                            .into_iter()
                            .map(|(key, lang, code)| (key, tint::read_and_keep(key, &lang, &code)))
                            .collect()
                    })
                    .await;
                this.update(cx, |this, cx| {
                    this.tinting = None;
                    // The map is the reply's alone between renders: changed in place.
                    Rc::make_mut(&mut this.tints).extend(read);
                    cx.notify();
                })
                .ok();
            }));
        }
        self.selectable(document, pieces, window, cx)
    }
}
