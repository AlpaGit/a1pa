//! Markdown as terminal lines (AGENTS.md §5: pulldown-cmark, rendered natively): titles and
//! emphasis by weight, lists with their marks, quotes behind a quiet bar, code on a background of
//! its own (or behind a quiet gutter where the theme gives code none), tables in columns when they
//! fit. Rendered once per reply and width, then kept. Links, written as links or as bare
//! addresses, say where they landed (`Links`): a terminal that opens links gets them there.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

mod code;
mod links;
mod table;

use crate::theme;
use crate::wrap::{self, width};
use links::Part;
pub use links::{Links, SEP, file_url, labeled_link, plain_linked};

/// A reply's lines at `width` cells.
pub fn render(text: &str, width: usize) -> Vec<Line<'static>> {
    render_linked(text, width).0
}

/// A reply's lines at `width` cells, and where its links are.
pub fn render_linked(text: &str, width: usize) -> (Vec<Line<'static>>, Links) {
    let mut r = Renderer {
        width: width.max(8),
        out: Vec::new(),
        spans: Vec::new(),
        parts: Vec::new(),
        styles: Vec::new(),
        frames: Vec::new(),
        code: None,
        table: None,
        links: Vec::new(),
        found: Links::default(),
        blank: false,
    };
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for ev in Parser::new_ext(text, options) {
        r.event(ev);
    }
    r.flush();
    while r.out.last().is_some_and(|l| l.width() == 0) {
        r.out.pop();
    }
    (r.out, r.found)
}

/// A container the lines are in.
enum Frame {
    Quote,
    List {
        next: Option<u64>,
    },
    /// A list item: its mark shows on its first line, its width indents the others.
    Item {
        mark: String,
        shown: bool,
    },
}

struct Table {
    rows: Vec<Vec<Vec<Span<'static>>>>,
    head: usize,
}

struct Renderer {
    width: usize,
    out: Vec<Line<'static>>,
    /// The text of the block being read, and what each span is to links.
    spans: Vec<Span<'static>>,
    parts: Vec<Part>,
    styles: Vec<Style>,
    frames: Vec<Frame>,
    /// A code block being read: its language and text.
    code: Option<(String, String)>,
    table: Option<Table>,
    /// Links open: their target, and where their text starts in `spans`.
    links: Vec<(String, usize)>,
    /// The links found so far, and where they landed.
    found: Links,
    /// A blank line goes before the next block.
    blank: bool,
}

impl Renderer {
    fn style(&self) -> Style {
        self.styles
            .iter()
            .fold(theme::text(), |acc, s| acc.patch(*s))
    }

    fn push_text(&mut self, text: &str) {
        let style = self.style();
        if let Some((_, code)) = &mut self.code {
            code.push_str(text);
            return;
        }
        // Allocated: the span owns its text (the block's lines keep it).
        self.put(Span::styled(text.to_string(), style), Part::Text);
    }

    /// A span of the block being read.
    fn put(&mut self, span: Span<'static>, part: Part) {
        self.spans.push(span);
        self.parts.push(part);
    }

    fn event(&mut self, ev: Event<'_>) {
        match ev {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) => self.push_text(&t),
            Event::Code(t) | Event::InlineMath(t) => {
                let style = self.style().patch(theme::inline_code());
                self.put(Span::styled(t.to_string(), style), Part::Fixed);
            }
            Event::DisplayMath(t) => {
                self.flush();
                self.code_block("", &t);
            }
            Event::Html(t) | Event::InlineHtml(t) => {
                if self.code.is_some() {
                    self.push_text(&t);
                } else {
                    let style = self.style().patch(theme::faint());
                    let span = Span::styled(t.trim_end_matches('\n').to_string(), style);
                    self.put(span, Part::Fixed);
                }
            }
            Event::FootnoteReference(t) => {
                self.put(Span::styled(format!("[{t}]"), theme::faint()), Part::Fixed);
            }
            Event::SoftBreak => self.push_text(" "),
            Event::HardBreak => self.push_text("\n"),
            Event::Rule => {
                self.flush();
                // A rule is decoration only: a copy leaves out its line and the air above it,
                // the blocks around it a blank line apart as any two are.
                let above = self.out.len();
                self.space();
                for line in above..=self.out.len() {
                    self.found.leads.push((line, u16::MAX));
                }
                let (first, _) = self.prefixes();
                let room = self.width.saturating_sub(prefix_width(&first));
                let mut spans = first;
                spans.push(Span::styled("─".repeat(room), theme::faint()));
                self.out.push(Line::from(spans));
                self.blank = true;
            }
            Event::TaskListMarker(done) => {
                let mark = if done { "[x] " } else { "[ ] " };
                self.put(Span::styled(mark, theme::faint()), Part::Fixed);
            }
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph | Tag::HtmlBlock | Tag::FootnoteDefinition(_) => self.flush(),
            Tag::Heading { .. } => {
                self.flush();
                self.styles.push(theme::strong());
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.space();
                self.frames.push(Frame::Quote);
                self.styles.push(theme::faint().patch(theme::italic()));
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split([' ', ',', '{']).next().unwrap_or("").to_string()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
            }
            Tag::List(start) => {
                self.flush();
                if !self.in_list() {
                    self.space();
                }
                self.frames.push(Frame::List { next: start });
            }
            Tag::Item => {
                self.flush();
                let mark = match self.frames.iter_mut().rev().find_map(|f| match f {
                    Frame::List { next } => Some(next),
                    _ => None,
                }) {
                    Some(Some(n)) => {
                        let mark = format!("{n}. ");
                        *n += 1;
                        mark
                    }
                    _ => "- ".to_string(),
                };
                self.frames.push(Frame::Item { mark, shown: false });
            }
            Tag::Table(_) => {
                self.flush();
                self.table = Some(Table {
                    rows: Vec::new(),
                    head: 0,
                });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(t) = &mut self.table {
                    t.rows.push(Vec::new());
                }
            }
            Tag::TableCell => {
                self.spans.clear();
                self.parts.clear();
            }
            Tag::Emphasis => self.styles.push(theme::italic()),
            Tag::Strong => self.styles.push(theme::strong()),
            Tag::Strikethrough => self.styles.push(theme::struck()),
            Tag::Superscript | Tag::Subscript => self.styles.push(Style::new()),
            Tag::Link { dest_url, .. } => {
                self.links.push((dest_url.to_string(), self.spans.len()));
                self.styles.push(theme::link());
            }
            Tag::Image { .. } => {
                self.styles.push(theme::faint());
                self.push_text("[");
            }
            Tag::MetadataBlock(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition => self.flush(),
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::HtmlBlock | TagEnd::FootnoteDefinition => {
                self.flush();
                self.blank = true;
            }
            TagEnd::Heading(_) => {
                self.flush();
                self.styles.pop();
                self.blank = true;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.frames.pop();
                self.styles.pop();
                self.blank = true;
            }
            TagEnd::CodeBlock => {
                if let Some((lang, text)) = self.code.take() {
                    self.code_block(&lang, &text);
                }
            }
            TagEnd::List(_) => {
                self.flush();
                self.frames.pop();
                if !self.in_list() {
                    self.blank = true;
                }
            }
            TagEnd::Item => {
                self.flush();
                self.frames.pop();
            }
            TagEnd::Table => {
                if let Some(t) = self.table.take() {
                    self.render_table(t);
                }
            }
            TagEnd::TableHead => {
                if let Some(t) = &mut self.table {
                    t.head = t.rows.len();
                }
            }
            TagEnd::TableRow => {}
            TagEnd::TableCell => {
                // A table's cells are laid out apart: their links stay text.
                self.parts.clear();
                let cell = std::mem::take(&mut self.spans);
                if let Some(row) = self.table.as_mut().and_then(|t| t.rows.last_mut()) {
                    row.push(cell);
                }
            }
            TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript => {
                self.styles.pop();
            }
            TagEnd::Link => {
                self.styles.pop();
                if let Some((url, at)) = self.links.pop() {
                    let label: String = self.spans[at.min(self.spans.len())..]
                        .iter()
                        .map(|s| s.content.as_ref())
                        .collect();
                    let shown = url.trim_start_matches("mailto:");
                    if !url.is_empty() && label.trim() != shown {
                        self.put(
                            Span::styled(format!(" ({url})"), theme::faint()),
                            Part::Fixed,
                        );
                    }
                    // The label and the address after it open the link (not in a table, whose
                    // cells are laid out apart).
                    if let Some(k) = self.table.is_none().then(|| self.target(&url)).flatten() {
                        let from = at.min(self.parts.len());
                        for part in &mut self.parts[from..] {
                            *part = Part::Link(k);
                        }
                    }
                }
            }
            TagEnd::Image => {
                self.push_text("]");
                self.styles.pop();
            }
            TagEnd::MetadataBlock(_)
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition => self.flush(),
        }
    }

    fn in_list(&self) -> bool {
        self.frames.iter().any(|f| matches!(f, Frame::List { .. }))
    }

    /// The blank line due before a block, if any.
    fn space(&mut self) {
        if self.blank && !self.out.is_empty() {
            let (_, rest) = self.prefixes_peek();
            // Inside a quote, its bar: a copy takes the line empty.
            let bars = u16::try_from(prefix_width(&rest)).unwrap_or(u16::MAX - 1);
            if bars > 0 {
                self.found.leads.push((self.out.len(), bars));
            }
            self.out.push(Line::from(rest).style(Style::new()));
        }
        self.blank = false;
    }

    /// The prefixes of the next line and of the lines after it: quote bars, list marks and
    /// indents. A list item's mark is taken by the first line that asks.
    fn prefixes(&mut self) -> (Vec<Span<'static>>, Vec<Span<'static>>) {
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for f in &mut self.frames {
            match f {
                Frame::Quote => {
                    first.push(Span::styled("│ ", theme::faint()));
                    rest.push(Span::styled("│ ", theme::faint()));
                }
                Frame::List { .. } => {}
                Frame::Item { mark, shown } => {
                    let indent = " ".repeat(width(mark));
                    if *shown {
                        first.push(Span::raw(indent.clone()));
                    } else {
                        first.push(Span::styled(mark.clone(), theme::faint()));
                        *shown = true;
                    }
                    rest.push(Span::raw(indent));
                }
            }
        }
        (first, rest)
    }

    /// The cells the next line's prefix gives to quote bars, up to the last of them, as long as
    /// no list mark comes before it (a mark is the text's, and stays in a copy): 0 outside a
    /// quote.
    fn bars(&self) -> u16 {
        let mut cells = 0usize;
        let mut bars = 0usize;
        for f in &self.frames {
            match f {
                Frame::Quote => {
                    cells += 2;
                    bars = cells;
                }
                Frame::List { .. } => {}
                Frame::Item { shown: false, .. } => break,
                Frame::Item { mark, shown: true } => cells += width(mark),
            }
        }
        u16::try_from(bars).unwrap_or(u16::MAX - 1)
    }

    /// The prefixes without taking any mark (blank lines).
    fn prefixes_peek(&self) -> (Vec<Span<'static>>, Vec<Span<'static>>) {
        let mut rest = Vec::new();
        for f in &self.frames {
            match f {
                Frame::Quote => rest.push(Span::styled("│", theme::faint())),
                Frame::List { .. } => {}
                Frame::Item { .. } => {}
            }
        }
        (Vec::new(), rest)
    }

    /// The text read so far, as lines.
    fn flush(&mut self) {
        if self.spans.is_empty() || self.table.is_some() {
            return;
        }
        let spans = std::mem::take(&mut self.spans);
        let parts = std::mem::take(&mut self.parts);
        if spans.iter().all(|s| s.content.trim().is_empty()) {
            return;
        }
        let (spans, parts) = self.bare_links(spans, parts);
        self.space();
        let bars = self.bars();
        let (first, rest) = self.prefixes();
        let tags = parts.iter().map(|p| match p {
            Part::Link(k) => Some(*k),
            _ => None,
        });
        let wrapped = wrap::wrap_tagged(spans.iter().zip(tags), self.width, &first, &rest);
        let indent = u16::try_from(prefix_width(&rest)).unwrap_or(u16::MAX - 1);
        // The first line's quote bars, which a copy leaves out as it leaves out the indent of
        // the lines after it (`keep`).
        if bars > 0 {
            self.found.leads.push((self.out.len(), bars));
        }
        self.keep(wrapped, indent);
    }
}

fn prefix_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|s| width(&s.content)).sum()
}

/// `s` padded with spaces to `w` cells, in one style.
fn pad(s: &str, w: usize, style: Style) -> Vec<Span<'static>> {
    let fill = w.saturating_sub(width(s));
    vec![Span::styled(format!("{s}{}", " ".repeat(fill)), style)]
}

/// `s` cut into pieces of `w` cells at most.
fn chunks(s: &str, w: usize) -> Vec<String> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut out = vec![String::new()];
    let mut cur = 0;
    for g in s.graphemes(true) {
        let gw = width(g);
        if cur + gw > w && cur > 0 {
            out.push(String::new());
            cur = 0;
        }
        if let Some(last) = out.last_mut() {
            last.push_str(g);
        }
        cur += gw;
    }
    out
}

#[cfg(test)]
mod tests;
