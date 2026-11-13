//! The builder that turns the parser's events into the model the renderer walks.

use pulldown_cmark::{Alignment, CodeBlockKind, Event, Tag, TagEnd};

use crate::markdown::model::{
    Align, Block, CODE_PAD, COMMAND_LINK, Inline, ListItem, SpanStyle, Table, command_like,
};

pub(super) enum Container {
    Quote(Vec<Block>),
    List {
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    Item(ListItem),
}

#[derive(Default)]
pub(super) struct TableBuilder {
    pub(super) aligns: Vec<Align>,
    pub(super) head: Vec<Inline>,
    pub(super) rows: Vec<Vec<Inline>>,
    pub(super) row: Vec<Inline>,
}

#[derive(Default)]
pub(super) struct Builder {
    pub(super) blocks: Vec<Block>,
    pub(super) starts: Vec<usize>,
    pub(super) top_start: usize,
    pub(super) stack: Vec<Container>,
    pub(super) inline: Option<Inline>,
    /// The inline content was not opened by a paragraph tag (tight list items).
    pub(super) implicit: bool,
    pub(super) heading: Option<u8>,
    pub(super) style: SpanStyle,
    pub(super) strong: usize,
    pub(super) emphasis: usize,
    pub(super) strike: usize,
    /// Link (or image) destinations being read, innermost last, with the text length at start.
    pub(super) links: Vec<(usize, usize, String)>,
    pub(super) code: Option<(Option<String>, String)>,
    pub(super) table: Option<TableBuilder>,
    /// A formula on its own lines was just set apart: the line breaks after it are not text.
    pub(super) after_display: bool,
    /// The code block ending was closed by its fence (not still being written).
    pub(super) code_closed: bool,
    /// The formula in a line being read is a price between two dollars (`$20) and ($30`).
    pub(super) price: bool,
    /// Inside a paragraph's own tags (a tight list item's text has none).
    pub(super) in_paragraph: bool,
    /// A soft line break is kept as a line break (a user's message, `Document::lines`).
    pub(super) lines: bool,
}

impl Builder {
    pub(super) fn finish(mut self) -> (Vec<Block>, Vec<usize>) {
        self.flush_implicit();
        (self.blocks, self.starts)
    }

    pub(super) fn push_block(&mut self, block: Block) {
        match self.stack.last_mut() {
            None => {
                self.blocks.push(block);
                self.starts.push(self.top_start);
            }
            Some(Container::Quote(blocks)) => blocks.push(block),
            Some(Container::Item(item)) => item.blocks.push(block),
            Some(Container::List { items, .. }) => items.push(ListItem {
                task: None,
                blocks: vec![block],
            }),
        }
    }

    pub(super) fn ensure_inline(&mut self) -> &mut Inline {
        if self.inline.is_none() {
            self.implicit = true;
        }
        self.inline.get_or_insert_with(Inline::default)
    }

    pub(super) fn flush_implicit(&mut self) {
        if self.implicit {
            self.implicit = false;
            if let Some(inline) = self.inline.take().filter(|inline| !inline.is_empty()) {
                self.push_block(Block::Paragraph(inline));
            }
        }
    }

    pub(super) fn refresh_style(&mut self) {
        self.style.strong = self.strong > 0;
        self.style.emphasis = self.emphasis > 0;
        self.style.strike = self.strike > 0;
    }

    pub(super) fn text(&mut self, text: &str) {
        if let Some((_, code)) = &mut self.code {
            code.push_str(text);
            return;
        }
        if self.after_display {
            let text = text.trim_start();
            if text.is_empty() {
                return;
            }
            self.after_display = false;
            return self.text(text);
        }
        let style = self.style;
        let inline = self.ensure_inline();
        if style.link.is_some() {
            inline.push(text, style);
        } else {
            inline.push_linkified(text, style);
        }
    }

    pub(super) fn start_link(&mut self, url: &str) {
        let inline = self.ensure_inline();
        inline.links.push(url.to_owned());
        let index = inline.links.len() - 1;
        let at = inline.text.len();
        self.links.push((index, at, url.to_owned()));
        self.style.link = Some(index);
    }

    pub(super) fn end_link(&mut self, image: bool) {
        if let Some((_, at, url)) = self.links.pop() {
            // An image without alt text still shows (and links to) its address.
            if image
                && self
                    .inline
                    .as_ref()
                    .is_some_and(|inline| inline.text.len() == at)
            {
                let style = self.style;
                self.ensure_inline().push(&url, style);
            }
        }
        self.style.link = self.links.last().map(|(index, _, _)| *index);
    }

    pub(super) fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => self.text(&text),
            Event::Code(code) => {
                let style = SpanStyle {
                    code: true,
                    ..self.style
                };
                // A command a reply writes (`/review`): a link its view draws as one only where
                // the registry knows it (`Markdown::commands`); a user's message stays as typed.
                let command = !self.lines && style.link.is_none() && command_like(&code);
                let inline = self.ensure_inline();
                inline.push(CODE_PAD, style);
                let words = match command {
                    true => {
                        // Allocated: the link's address, once per command written.
                        inline.links.push(format!("{COMMAND_LINK}{code}"));
                        SpanStyle {
                            link: Some(inline.links.len() - 1),
                            ..style
                        }
                    }
                    false => style,
                };
                inline.push(&code, words);
                inline.push(CODE_PAD, style);
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                let style = self.style;
                self.ensure_inline().push(&html, style);
            }
            Event::InlineMath(tex) => self.inline_math(&tex),
            Event::DisplayMath(tex) => self.display_math(&tex),
            Event::FootnoteReference(label) => self.text(&format!("[^{label}]")),
            Event::SoftBreak => self.text(if self.lines { "\n" } else { " " }),
            Event::HardBreak if self.after_display => {}
            Event::HardBreak => self.text("\n"),
            Event::Rule => {
                self.flush_implicit();
                self.push_block(Block::Rule);
            }
            Event::TaskListMarker(done) => {
                if let Some(Container::Item(item)) = self.stack.last_mut() {
                    item.task = Some(done);
                }
            }
        }
    }

    pub(super) fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph | Tag::HtmlBlock => {
                self.in_paragraph = true;
                self.flush_implicit();
                self.inline = Some(Inline::default());
            }
            Tag::Heading { level, .. } => {
                self.flush_implicit();
                self.inline = Some(Inline::default());
                self.heading = Some(level as u8);
            }
            Tag::BlockQuote(_) => {
                self.flush_implicit();
                self.stack.push(Container::Quote(Vec::new()));
            }
            Tag::CodeBlock(kind) => {
                self.flush_implicit();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split(|c: char| c.is_whitespace() || c == ',' || c == '{')
                        .next()
                        .filter(|lang| !lang.is_empty())
                        .map(str::to_owned),
                    CodeBlockKind::Indented => None,
                };
                self.code = Some((lang, String::new()));
            }
            Tag::List(start) => {
                self.flush_implicit();
                self.stack.push(Container::List {
                    start,
                    items: Vec::new(),
                });
            }
            Tag::Item => self.stack.push(Container::Item(ListItem::default())),
            Tag::Table(aligns) => {
                self.flush_implicit();
                self.table = Some(TableBuilder {
                    aligns: aligns
                        .into_iter()
                        .map(|align| match align {
                            Alignment::Center => Align::Center,
                            Alignment::Right => Align::Right,
                            Alignment::Left | Alignment::None => Align::Left,
                        })
                        .collect(),
                    ..Default::default()
                });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    table.row.clear();
                }
            }
            Tag::TableCell => {
                self.inline = Some(Inline::default());
            }
            Tag::Emphasis => {
                self.emphasis += 1;
                self.refresh_style();
            }
            Tag::Strong => {
                self.strong += 1;
                self.refresh_style();
            }
            Tag::Strikethrough => {
                self.strike += 1;
                self.refresh_style();
            }
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => self.start_link(&dest_url),
            Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Superscript
            | Tag::Subscript
            | Tag::MetadataBlock(_) => {}
        }
    }

    pub(super) fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::HtmlBlock => {
                self.implicit = false;
                self.in_paragraph = false;
                self.after_display = false;
                if let Some(mut inline) = self.inline.take() {
                    if matches!(tag, TagEnd::HtmlBlock) {
                        let trimmed = inline.text.trim_end().len();
                        inline.text.truncate(trimmed);
                        for span in &mut inline.spans {
                            span.range.end = span.range.end.min(trimmed);
                        }
                        inline.spans.retain(|span| !span.range.is_empty());
                    }
                    if !inline.is_empty() {
                        self.push_block(Block::Paragraph(inline));
                    }
                }
            }
            TagEnd::Heading(_) => {
                self.implicit = false;
                let content = self.inline.take().unwrap_or_default();
                let level = self.heading.take().unwrap_or(1);
                self.push_block(Block::Heading { level, content });
            }
            TagEnd::BlockQuote(_) => {
                self.flush_implicit();
                if let Some(Container::Quote(blocks)) = self.stack.pop() {
                    self.push_block(Block::Quote(blocks));
                }
            }
            TagEnd::CodeBlock => {
                if let Some((lang, mut code)) = self.code.take() {
                    if code.ends_with('\n') {
                        code.pop();
                    }
                    let chart = (self.code_closed && lang.as_deref() == Some("mermaid"))
                        .then(|| crate::markdown::diagram::parse(&code))
                        .flatten();
                    match chart {
                        Some(chart) => self.push_block(Block::Diagram {
                            chart: chart.into(),
                            source: code,
                        }),
                        None => self.push_block(Block::Code {
                            lang,
                            code,
                            closed: self.code_closed,
                        }),
                    }
                }
            }
            TagEnd::List(_) => {
                self.flush_implicit();
                if let Some(Container::List { start, items }) = self.stack.pop() {
                    self.push_block(Block::List { start, items });
                }
            }
            TagEnd::Item => {
                self.flush_implicit();
                if let Some(Container::Item(item)) = self.stack.pop() {
                    match self.stack.last_mut() {
                        Some(Container::List { items, .. }) => items.push(item),
                        // An item outside a list cannot come from the parser; keep its content.
                        _ => {
                            for block in item.blocks {
                                self.push_block(block);
                            }
                        }
                    }
                }
            }
            TagEnd::TableCell => {
                let cell = self.inline.take().unwrap_or_default();
                if let Some(table) = &mut self.table {
                    table.row.push(cell);
                }
            }
            TagEnd::TableHead => {
                if let Some(table) = &mut self.table {
                    table.head = std::mem::take(&mut table.row);
                }
            }
            TagEnd::TableRow => {
                if let Some(table) = &mut self.table {
                    let row = std::mem::take(&mut table.row);
                    table.rows.push(row);
                }
            }
            TagEnd::Table => {
                if let Some(table) = self.table.take() {
                    self.push_block(Block::Table(Table {
                        aligns: table.aligns,
                        head: table.head,
                        rows: table.rows,
                    }));
                }
            }
            TagEnd::Emphasis => {
                self.emphasis = self.emphasis.saturating_sub(1);
                self.refresh_style();
            }
            TagEnd::Strong => {
                self.strong = self.strong.saturating_sub(1);
                self.refresh_style();
            }
            TagEnd::Strikethrough => {
                self.strike = self.strike.saturating_sub(1);
                self.refresh_style();
            }
            TagEnd::Link => self.end_link(false),
            TagEnd::Image => self.end_link(true),
            TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::MetadataBlock(_) => {}
        }
    }
}
