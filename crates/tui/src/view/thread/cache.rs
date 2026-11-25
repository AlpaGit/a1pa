//! What the thread's items are drawn as, kept per width: a reply rendered once (its links with
//! it), the others' lines, the reply being written as far as it can show.

use std::collections::HashMap;

use alpaa_core::Kind;
use alpaa_engine::activity::said::activity_line;
use alpaa_engine::stream;
use ratatui::text::{Line, Span};

use super::super::{INSET, cards, indent, steps};
use crate::app::Thread;
use crate::items::Item;
use crate::markdown::{self, Links};
use crate::{texts, theme, wrap};

/// What an item's lines were drawn from: its length (or its steps' count), for a reply the
/// duration of the turn it ended (`waiting::kept`), and whether it was the last reply of a window
/// (its turn may go on past it: drawn again once more is loaded).
type Drawn = (usize, Option<i64>, bool);

/// Replies rendered once per width: the conversation shown's, by item.
#[derive(Default)]
pub struct Cache {
    id: Option<String>,
    width: usize,
    /// The thread's window (`Thread::window`): another one drops the lines of the messages it
    /// replaced.
    window: u64,
    /// The theme they were drawn with (`theme::generation`).
    theme: u64,
    /// The language they were drawn in: a step's line is the engine's text.
    lang: Option<alpaa_engine::lang::Lang>,
    /// By an item's first message: what it was drawn from, its lines and their links.
    pub(super) items: HashMap<u64, (Drawn, Vec<Line<'static>>, Links)>,
    /// The reply being written: its run, the length shown, its lines and their links.
    live: Option<(u64, usize, Vec<Line<'static>>, Links)>,
    /// The pace it shows at (`stream::Pace`), its source's rhythm learned for the conversation,
    /// and the run it paces (`Thread::stream_gen`).
    pace: (u64, stream::Pace),
}

impl Cache {
    pub(super) fn reset_for(&mut self, id: &str, width: usize, window: u64) {
        let theme = crate::theme::generation();
        let lang = Some(alpaa_engine::lang::current());
        let same = self.id.as_deref() == Some(id);
        if !same
            || self.width != width
            || self.window != window
            || self.theme != theme
            || self.lang != lang
        {
            // Drawn again, the same conversation keeps its pace: no word shown goes.
            let pace = match same {
                true => std::mem::take(&mut self.pace),
                false => Default::default(),
            };
            *self = Cache {
                // The conversation's id, kept to tell when another is shown.
                id: Some(id.to_string()),
                width,
                window,
                theme,
                lang,
                pace,
                ..Cache::default()
            };
        }
    }

    /// Some of what the reply being written may show is still held back by its pace: the
    /// screen is drawn again a frame from now, though nothing new arrives.
    pub fn next_frame(&self) -> Option<std::time::Duration> {
        self.pace.1.next_frame(std::time::Instant::now())
    }

    /// How much of the reply being written shows, as of the last frame.
    pub(super) fn live_len(&self) -> usize {
        self.live.as_ref().map_or(0, |l| l.1)
    }

    pub(super) fn item(&mut self, item: &Item, around: &Around<'_>, width: usize) {
        let (first, len) = match item {
            Item::User { first, text } => (*first, text.len()),
            Item::Agent { first, text } => (*first, text.len()),
            Item::Other { first, text, .. } => (*first, text.len()),
            // A step logged (a later page of a call too: its change reads it whole), the turn
            // ending, or the steps unfolded draws them again.
            Item::Steps {
                first, last, live, ..
            } => (
                *first,
                4 * (*last - *first) as usize
                    + 2 * usize::from(*live)
                    + usize::from(around.unfolded),
            ),
        };
        // A reply that ends a long turn keeps its duration under it, once the turn is over.
        // Looked up for a reply drawn again or the last one only (the others' cannot change):
        // a lookup walks back to its turn's first message.
        let cached = self.items.get(&first);
        let edge = around.edge == Some(first);
        let took = match item {
            Item::Agent { first, .. }
                if around.last_reply == Some(*first)
                    || cached.is_none_or(|(drawn, ..)| drawn.0 != len || drawn.2) =>
            {
                alpaa_engine::waiting::kept(around.roots, *first, around.over, around.begans)
            }
            Item::Agent { .. } => cached.and_then(|(drawn, ..)| drawn.1),
            _ => None,
        };
        if self
            .items
            .get(&first)
            .is_some_and(|(l, ..)| *l == (len, took, edge))
        {
            return;
        }
        let (mut lines, links) = item_lines(item, around, width);
        lines.extend(took.map(super::super::waiting::took));
        self.items.insert(first, ((len, took, edge), lines, links));
    }

    /// The reply being written, rendered again only when more of it can show, at its source's
    /// pace. Cloned: the frame draws its copy while the cache keeps its own for the next frame.
    pub(super) fn live(&mut self, t: &Thread, width: usize) -> (Vec<Line<'static>>, Links) {
        let (paced, pace) = &mut self.pace;
        if *paced != t.stream_gen {
            pace.restart();
            *paced = t.stream_gen;
        }
        let ready = pace.show(&t.streaming, std::time::Instant::now());
        if let Some((generation, len, lines, links)) = &self.live
            && *generation == t.stream_gen
            && *len == ready
        {
            return (lines.clone(), links.clone());
        }
        let (lines, links) = if ready > 0 {
            reply(&t.streaming[..ready], width)
        } else {
            (Vec::new(), Links::default())
        };
        self.live = Some((t.stream_gen, ready, lines.clone(), links.clone()));
        (lines, links)
    }
}

/// A reply's lines, lined up with the text of the user's messages, and their links.
pub(super) fn reply(text: &str, width: usize) -> (Vec<Line<'static>>, Links) {
    let (lines, found) = markdown::render_linked(text, width.saturating_sub(INSET));
    let mut links = Links::default();
    links.put_below(found, 0, INSET as u16);
    (indent(lines, INSET), links)
}

/// One quiet line, its mark first, at the replies' indent, with what a copy leaves out of each
/// of its lines (the indent and the mark) and where a line cut for the width goes on, which a
/// copy joins again.
pub(super) fn quiet_linked(mark: &str, text: &str, width: usize) -> (Vec<Line<'static>>, Links) {
    // Allocated: the line's prefixes and its text as a span, owned by the lines.
    let first = [
        Span::raw(" ".repeat(INSET)),
        Span::styled(format!("{mark} "), theme::faint()),
    ];
    let rest = [Span::raw(" ".repeat(INSET + wrap::width(mark) + 1))];
    let span = Span::styled(text.to_string(), theme::faint());
    let wrapped = wrap::wrap_tagged([(&span, None)], width, &first, &rest);
    let lead = u16::try_from(INSET + wrap::width(mark) + 1).unwrap_or(u16::MAX - 1);
    let links = Links {
        // Owned: a lead a line, a line or two.
        leads: (0..wrapped.lines.len()).map(|l| (l, lead)).collect(),
        cuts: wrapped.cuts,
        ..Links::default()
    };
    (wrapped.lines, links)
}

/// Quiet text at the replies' indent.
pub(super) fn quiet_text(text: &str, width: usize) -> Vec<Line<'static>> {
    indent(
        wrap::wrap_plain(text, theme::faint(), width.saturating_sub(INSET), &[], &[]),
        INSET,
    )
}

/// What an item's lines are drawn with, besides itself: the messages its steps unfold from, the
/// conversation's folders (the paths changed show from them), whether steps show unfolded.
pub(super) struct Around<'a> {
    pub roots: &'a std::collections::BTreeMap<u64, alpaa_engine::Root>,
    pub folders: &'a [std::path::PathBuf],
    /// The data folder: where a file a message names is on this machine.
    pub data: &'a std::path::Path,
    pub unfolded: bool,
    /// No turn is at work: the last reply of all ends its turn.
    pub over: bool,
    /// When each turn seen at work began (`waiting::kept`).
    pub begans: &'a [alpaa_engine::Began],
    /// The last reply's first message: its duration may still change.
    pub last_reply: Option<u64>,
    /// The last reply of a window around a far message (its turn may go on past the window).
    pub edge: Option<u64>,
}

/// An item's lines, and the links of a reply among them.
fn item_lines(item: &Item, around: &Around<'_>, width: usize) -> (Vec<Line<'static>>, Links) {
    match item {
        // The answers to the agent's questions, as a1pa made the message: in the interface's
        // words (`questions::said`).
        Item::User { text, .. } => match alpaa_engine::questions::said::read(Kind::User, text) {
            Some(said) => cards::user(&alpaa_engine::questions::said::plain(&said), width),
            None => cards::user(text, width),
        },
        Item::Agent { text, .. } => reply(text, width),
        Item::Steps {
            activity,
            live,
            first,
            last,
            ..
        } => {
            let (mut lines, mut links) = quiet_linked("◇", &activity_line(activity, *live), width);
            // The images its calls made, folded or not: each where it is, a link the system
            // opens (its viewer), Ctrl and a click.
            for image in &activity.made {
                // Allocated: a few spaces a line, owned by its span; the image's place on this
                // machine (the journal names it from the data folder), once per drawing.
                let pad = || Span::raw(" ".repeat(crate::view::INSET + 2));
                let path = alpaa_engine::files::on_machine(around.data, &image.path);
                let path = path.to_string_lossy();
                let (more, linked) = crate::markdown::labeled_link(
                    alpaa_engine::activity::said::image_kept(),
                    &path,
                    &crate::markdown::file_url(&path),
                    crate::theme::faint(),
                    width,
                    (&[pad()], &[pad()]),
                );
                links.put_below(linked, lines.len(), 0);
                lines.extend(more);
            }
            // The images its calls showed (`show_image`), each a link of its own as above, the
            // line said under them muted after them.
            for group in &activity.shown {
                for image in &group.images {
                    // Allocated: as above, a few spaces a line and the image's place.
                    let pad = || Span::raw(" ".repeat(crate::view::INSET + 2));
                    let path = alpaa_engine::files::on_machine(around.data, &image.path);
                    let path = path.to_string_lossy();
                    let (more, linked) = crate::markdown::labeled_link(
                        alpaa_engine::activity::said::image_kept(),
                        &path,
                        &crate::markdown::file_url(&path),
                        crate::theme::faint(),
                        width,
                        (&[pad()], &[pad()]),
                    );
                    links.put_below(linked, lines.len(), 0);
                    lines.extend(more);
                }
                let caption = group.caption.trim();
                if !caption.is_empty() {
                    // Allocated: the lines' lead, at the images' indent.
                    let pad = [Span::raw(" ".repeat(crate::view::INSET + 2))];
                    lines.extend(crate::wrap::wrap_plain(
                        caption,
                        crate::theme::faint(),
                        width,
                        &pad,
                        &pad,
                    ));
                }
            }
            if around.unfolded {
                let (more, linked) =
                    steps::unfolded(around.roots, (*first, *last), *live, around.folders, width);
                links.put_below(linked, lines.len(), 0);
                lines.extend(more);
            }
            (lines, links)
        }
        // A turn cut when the app closed goes on after its note, or stays cut: one quiet line,
        // in the interface's language, never the words the model got.
        Item::Other { kind, text, .. } if alpaa_engine::resume::is_note(*kind, text) => {
            quiet_linked("◇", alpaa_engine::resume::line(text), width)
        }
        // A report of the goal's reviewer: one quiet line, in the interface's language.
        Item::Other { kind, text, .. }
            if let Some(line) = alpaa_engine::goal::said::report_line(*kind, text) =>
        {
            quiet_linked("◇", &line, width)
        }
        // The note that opens a fresh start: its head as a quiet line, in the interface's
        // language, the brief under it.
        Item::Other { kind, text, .. }
            if *kind == Kind::Note
                && let Some((title, brief)) = alpaa_engine::fresh::read_note(text) =>
        {
            let head = alpaa_engine::fresh::note_head(title);
            let (mut lines, mut links) = quiet_linked("◇", &head, width);
            let (body, found) = reply(brief, width);
            links.put_below(found, lines.len(), 0);
            lines.extend(body);
            (lines, links)
        }
        // A report or a message of another conversation: one quiet line that names who sent it,
        // its words under it (a reply's and an approval's only with the steps unfolded, Ctrl+O).
        Item::Other { kind, text, .. }
            if let Some(r) = alpaa_engine::subchats::said::read(*kind, text) =>
        {
            use alpaa_engine::subchats::said;
            let (mut lines, mut links) = quiet_linked("◇", &said::line(&r), width);
            let shown = said::has_body(r.said) && (said::open(r.said) || around.unfolded);
            if !shown || r.body.trim().is_empty() {
                return (lines, links);
            }
            // A command's output cut in its message says where the whole of it is kept.
            let (body, found) = reply(&said::body(&r), width);
            links.put_below(found, lines.len(), 0);
            lines.extend(body);
            (lines, links)
        }
        Item::Other { kind, text, .. } => {
            let label = match kind {
                Kind::Work => texts::work_kind(),
                Kind::Ai => texts::ai_kind(),
                _ => texts::note_kind(),
            };
            let (mut lines, mut links) = quiet_linked("◆", label, width);
            let (text, found) = reply(text, width);
            links.put_below(found, lines.len(), 0);
            lines.extend(text);
            (lines, links)
        }
    }
}
