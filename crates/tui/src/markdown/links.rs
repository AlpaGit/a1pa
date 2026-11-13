//! The links of a reply: written as links, or bare web addresses in its text, said by where they
//! land on its lines (`Links`), for a terminal that opens them (`view::links`); and the bare
//! addresses of the user's own words (`plain_linked`). A bare address is found by the same rule
//! as the window's (`alpaa_ui`'s Markdown, which cannot take it from the engine) and drawn as a
//! link there too.

use std::fmt::Write as _;
use std::sync::Arc;

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::Renderer;
use crate::theme;
use crate::wrap::{self, Cut, Place};

/// The longest address a link carries to the terminal: past it, the text stays as it is
/// (terminals keep a couple of thousand bytes of one).
const LONGEST_URL: usize = 2048;

/// What rendered lines carry beyond their cells: their links' targets, and where each landed
/// (each place's tag is its target's number in `urls`); and the lines cut for the width, which
/// a copy joins again (`cuts`), and the cells of decoration a line starts with, which a copy
/// leaves out (`leads`). Cloned with the lines it goes with: the frame draws a copy of
/// the reply being written while the cache keeps its own. A target is shared with the click
/// that may come (`App::areas`), never copied each frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Links {
    pub urls: Vec<Arc<str>>,
    pub places: Vec<Place>,
    pub cuts: Vec<Cut>,
    /// A line, and the cells it starts with that a copy leaves out (its indent, a code block's
    /// gutter); `u16::MAX`: a line of decoration only (a code block's language).
    pub leads: Vec<(usize, u16)>,
    /// A table's row in columns, and the cell where each of its separators (` │ `, `SEP`
    /// cells) starts: a copy gives its cells apart by a tab, as a spreadsheet takes them.
    pub tabs: Vec<(usize, Vec<u16>)>,
}

/// The cells of a separator between two of a table's cells.
pub const SEP: u16 = 3;

impl Links {
    /// Takes `other`'s, for lines put after `line` lines of these and `x` cells to the right:
    /// its places and cuts moved there, its targets numbered after these (a place whose number
    /// would not fit is dropped: its text stays text).
    pub fn put_below(&mut self, other: Links, line: usize, x: u16) {
        let first = self.urls.len();
        // Moved: the other set's targets, shared as they were.
        self.urls.extend(other.urls);
        self.places.extend(other.places.into_iter().filter_map(|p| {
            let tag = u16::try_from(first + usize::from(p.tag)).ok()?;
            Some(Place {
                line: p.line + line,
                x: p.x.saturating_add(x),
                tag,
                ..p
            })
        }));
        self.cuts.extend(other.cuts.into_iter().map(|c| Cut {
            line: c.line + line,
            ..c
        }));
        self.leads.extend(
            other
                .leads
                .into_iter()
                .map(|(l, cells)| (l + line, cells.saturating_add(x))),
        );
        self.tabs
            .extend(other.tabs.into_iter().map(|(l, mut seps)| {
                for s in &mut seps {
                    *s = s.saturating_add(x);
                }
                (l + line, seps)
            }));
    }
}

/// `lead` then `label` drawn as a link to `url` (a file a1pa keeps, opened by the system), cut
/// into lines as `wrap::wrap` cuts it, in `style`: the lines, and their link. A target that
/// can't be carried leaves the label as text.
pub fn labeled_link(
    lead: &str,
    label: &str,
    url: &str,
    style: Style,
    width: usize,
    indent: (&[Span<'static>], &[Span<'static>]),
) -> (Vec<Line<'static>>, Links) {
    let mut links = Links::default();
    // Allocated: the line's two pieces, owned by the lines.
    let mut pieces: Vec<(Span<'static>, Option<u16>)> =
        vec![(Span::styled(lead.to_string(), style), None)];
    match carried(url) {
        Some(url) => {
            // Shared from here: the target goes with the lines, and with the click that may come.
            links.urls.push(url.into());
            let link = Span::styled(label.to_string(), style.patch(theme::link()));
            pieces.push((link, Some(0)));
        }
        None => pieces.push((Span::styled(label.to_string(), style), None)),
    }
    let wrapped = wrap::wrap_tagged(
        pieces.iter().map(|(s, tag)| (s, *tag)),
        width,
        indent.0,
        indent.1,
    );
    links.places = wrapped.places;
    links.cuts = wrapped.cuts;
    (wrapped.lines, links)
}

/// The `file:` address of `path`, as a terminal's link opens it: its separators as slashes, a
/// drive's path after a third slash, its blanks escaped.
pub fn file_url(path: &str) -> String {
    let path = path.replace('\\', "/").replace(' ', "%20");
    // Allocated: the address, once per file named.
    match path.starts_with('/') {
        true => format!("file://{path}"),
        false => format!("file:///{path}"),
    }
}

/// Plain text (the user's own words, never read as Markdown) cut into lines as `wrap::wrap`
/// cuts it, in `style`, its bare web addresses drawn as links: the lines, and their links.
pub fn plain_linked(
    text: &str,
    style: Style,
    width: usize,
    first: &[Span<'static>],
    rest: &[Span<'static>],
) -> (Vec<Line<'static>>, Links) {
    let mut links = Links::default();
    // Allocated: the text's pieces, cut where an address starts and ends (one without any).
    let mut pieces: Vec<(Span<'static>, Option<u16>)> = Vec::new();
    let mut cut = 0;
    for (a, b) in addresses(text) {
        let (Some(url), Ok(k)) = (carried(&text[a..b]), u16::try_from(links.urls.len())) else {
            continue;
        };
        // Shared from here: the target goes with the lines, and with the click that may come.
        links.urls.push(url.into());
        if a > cut {
            // Allocated: a piece of the text, owned by the lines.
            pieces.push((Span::styled(text[cut..a].to_string(), style), None));
        }
        // Drawn as a link, as in a reply. Allocated: the address, owned by the lines.
        let link = Span::styled(text[a..b].to_string(), style.patch(theme::link()));
        pieces.push((link, Some(k)));
        cut = b;
    }
    if cut < text.len() || pieces.is_empty() {
        // Allocated: the text's rest (all of it without an address), owned by the lines.
        pieces.push((Span::styled(text[cut..].to_string(), style), None));
    }
    let wrapped = wrap::wrap_tagged(pieces.iter().map(|(s, tag)| (s, *tag)), width, first, rest);
    links.places = wrapped.places;
    links.cuts = wrapped.cuts;
    (wrapped.lines, links)
}

/// What a span of the block being read is to links: plain text (a bare address in it is one),
/// fixed (code, a mark: never one), or a link's text, by its target's number. Copied: a tag of
/// a couple of bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Text,
    Fixed,
    Link(u16),
}

/// `url` as the terminal's sequence may carry it: a scheme of two letters or more first
/// (`https:`, `mailto:`; a path alone opens nothing, a Windows drive's letter included), no
/// control character (it would be read as the terminal's own sequence), every byte past
/// printable ASCII and every space escaped (the sequence takes bytes 33 to 126). None: it stays
/// text.
fn carried(url: &str) -> Option<String> {
    let scheme = url.split_once(':')?.0;
    let named = scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !named || url.len() > LONGEST_URL || url.chars().any(char::is_control) {
        return None;
    }
    // Allocated: the target kept with the lines, once per link.
    let mut out = String::with_capacity(url.len());
    for b in url.bytes() {
        if (33..=126).contains(&b) {
            out.push(b as char);
        } else {
            // Written in place: a String takes it without failing.
            let _ = write!(out, "%{b:02X}");
        }
    }
    Some(out)
}

impl Renderer {
    /// Takes a block's wrapped lines: their links' places, their cuts, and the indent the lines
    /// after the first start with (a list's, a quote's bar), which a copy leaves out.
    pub(super) fn keep(&mut self, wrapped: wrap::Wrapped, indent: u16) {
        let at = self.out.len();
        self.found
            .places
            .extend(wrapped.places.into_iter().map(|p| Place {
                line: p.line + at,
                ..p
            }));
        if indent > 0 {
            // After a cut or a hard break alike, a line starts with the indent.
            let more = wrapped.lines.len();
            self.found.leads.extend((1..more).map(|k| (at + k, indent)));
        }
        for c in wrapped.cuts {
            self.found.cuts.push(Cut {
                line: c.line + at,
                ..c
            });
        }
        self.out.extend(wrapped.lines);
    }

    /// Target `url` by its number, kept with the lines; None: it stays text (`carried`).
    pub(super) fn target(&mut self, url: &str) -> Option<u16> {
        let url = carried(url)?;
        let k = u16::try_from(self.found.urls.len()).ok()?;
        self.found.urls.push(url.into());
        Some(k)
    }

    /// The block's runs of plain text with their bare addresses made links: a span is cut where
    /// an address starts and ends (an address may run over several spans: the parser cuts text
    /// at some marks).
    pub(super) fn bare_links(
        &mut self,
        spans: Vec<Span<'static>>,
        parts: Vec<Part>,
    ) -> (Vec<Span<'static>>, Vec<Part>) {
        let any = spans
            .iter()
            .zip(&parts)
            .any(|(s, p)| *p == Part::Text && s.content.contains("http"));
        if !any {
            return (spans, parts);
        }
        // Owned: the block's spans again, a few more where addresses cut them.
        let (mut out, mut out_parts) = (Vec::with_capacity(spans.len()), Vec::new());
        let mut items = spans.into_iter().zip(parts).peekable();
        while let Some((span, part)) = items.next() {
            if part != Part::Text {
                out.push(span);
                out_parts.push(part);
                continue;
            }
            // Owned: the run's spans, moved out of the block's and back in, cut.
            let mut run = vec![span];
            while let Some((next, _)) = items.next_if(|(_, p)| *p == Part::Text) {
                run.push(next);
            }
            self.cut_run(run, &mut out, &mut out_parts);
        }
        (out, out_parts)
    }

    fn cut_run(
        &mut self,
        run: Vec<Span<'static>>,
        out: &mut Vec<Span<'static>>,
        parts: &mut Vec<Part>,
    ) {
        // Allocated: the run's text in one piece, to find addresses across its spans, and the
        // addresses found with their targets (a few).
        let all: String = run.iter().map(|s| s.content.as_ref()).collect();
        let found: Vec<(usize, usize, u16)> = addresses(&all)
            .filter_map(|(a, b)| Some((a, b, self.target(&all[a..b])?)))
            .collect();
        let mut start = 0;
        for span in run {
            let end = start + span.content.len();
            let mut touched = found
                .iter()
                .filter(|(a, b, _)| *a < end && *b > start)
                .peekable();
            if touched.peek().is_none() {
                // Moved as it is: no address in it.
                out.push(span);
                parts.push(Part::Text);
                start = end;
                continue;
            }
            let mut cut = start;
            for &(a, b, k) in touched {
                let (a, b) = (a.max(start), b.min(end));
                if a > cut {
                    // Allocated: a piece of the span, owned by the line it lands on.
                    out.push(Span::styled(all[cut..a].to_string(), span.style));
                    parts.push(Part::Text);
                }
                // Drawn as a link, as the window draws a bare address. Allocated: the address's
                // piece, owned by the line it lands on.
                let style = span.style.patch(theme::link());
                out.push(Span::styled(all[a..b].to_string(), style));
                parts.push(Part::Link(k));
                cut = b;
            }
            if cut < end {
                // Allocated: the span's rest, owned by the line it lands on.
                out.push(Span::styled(all[cut..end].to_string(), span.style));
                parts.push(Part::Text);
            }
            start = end;
        }
    }
}

/// The bare web addresses in `text`, by their bytes: from `http://` or `https://` to the next
/// space or quote, without the punctuation that ends a sentence, nor a closing parenthesis the
/// address did not open.
pub(super) fn addresses(text: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || {
        loop {
            let (start, scheme) = ["https://", "http://"]
                .iter()
                .filter_map(|s| text[from..].find(s).map(|ix| (from + ix, s.len())))
                .min_by_key(|(ix, _)| *ix)?;
            let tail = &text[start..];
            let mut end = tail
                .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`'))
                .unwrap_or(tail.len());
            while let Some(last) = tail[..end].chars().next_back() {
                let url = &tail[..end];
                let unbalanced = last == ')' && url.matches('(').count() < url.matches(')').count();
                if unbalanced
                    || matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | ']' | '}')
                {
                    end -= last.len_utf8();
                } else {
                    break;
                }
            }
            from = start + end.max(scheme);
            if end > scheme {
                return Some((start, start + end));
            }
        }
    })
}
