//! The parsed model turned into native GPUI elements, styled with theme tokens only. Each piece
//! of text drawn is listed with its layout, in order, for the selection (`select`).

mod changes;
mod figures;
mod lists;

use std::{cell::Cell, collections::HashMap, rc::Rc, sync::Arc};

use super::tint::Tints;

use gpui::{
    AnyElement, App, Div, FontStyle, FontWeight, Hsla, InteractiveElement, InteractiveText,
    IntoElement, MouseButton, ParentElement, SharedString, StatefulInteractiveElement,
    StrikethroughStyle, Styled, StyledText, TextRun, WeakEntity, Window, div,
    prelude::FluentBuilder,
};

use super::model::{Block, COMMAND_LINK, Inline};
use super::select::{Joint, PieceText, Spot, range_in};
use super::{Body, Found, Highlighter, Markdown, Tone};
use crate::components::icon_button::IconButton;
use crate::components::pointer_menu::{Pointed, point_at};
use crate::components::tooltip::Tooltip;
use crate::icon::IconName;
use crate::strings;
use crate::theme::{StyledExt, TextSize, Theme, radius, size, space};

pub(super) type LinkHandler = Rc<dyn Fn(&str, LinkWay, &mut Window, &mut App)>;

/// How a click asks a link to open: the usual way, or the other one (a middle click, or a click
/// with Cmd/Ctrl held), which a view that knows two ways to open an address gives it (the
/// shared browser and the system's). Copied: a choice, handed by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkWay {
    Usual,
    Other,
}

impl LinkWay {
    /// Whether the link opens in the shared browser, when that is the usual way or not.
    pub fn shared_browser(self, usually: bool) -> bool {
        usually != (self == LinkWay::Other)
    }
}

thread_local! {
    /// The way the last release over a reply's links asks for, and whether it was the left
    /// button's: noted as the release is captured, read by the click it makes, in the same
    /// dispatch (one pointer, on the UI thread).
    static RELEASED: Cell<(LinkWay, bool)> = const { Cell::new((LinkWay::Usual, true)) };
}
/// Whether a command a reply writes is known (`Markdown::commands`). Shared (`Rc`, one thread):
/// the view that draws the replies holds it, each reply asks it while it draws.
pub type Commands = Rc<dyn Fn(&str) -> bool>;

/// How text is drawn at the current depth of the tree.
#[derive(Clone, Copy)]
struct TextCtx {
    size: TextSize,
    color: Hsla,
    weight: FontWeight,
}

pub(super) struct Renderer {
    pub theme: Arc<Theme>,
    pub entity: WeakEntity<Markdown>,
    pub on_link: Option<LinkHandler>,
    /// The commands written in inline code that are known (`Markdown::known_commands`): links,
    /// the others code as written.
    pub known: Rc<Vec<String>>,
    pub copied: Option<usize>,
    highlight: Option<Highlighter>,
    /// Where the first word found is painted, told to the reply's view (`Markdown::found_at`);
    /// taken by the first text that holds one.
    found: Option<Found>,
    /// Counters for element ids. Streaming only appends, so earlier blocks keep their ids.
    code_blocks: usize,
    texts: usize,
    scrollers: usize,
    /// The text selected, start and end in reading order, drawn on the theme's selection.
    selection: Option<(Spot, Spot)>,
    /// The pieces of text drawn so far, in order: their words and their layouts (`select`).
    pub words: Vec<PieceText>,
    pub layouts: Vec<gpui::TextLayout>,
    /// What sets the next piece apart from the one before, and the marker copied before it.
    joint: Joint,
    lead: Option<SharedString>,
    /// What a code block's panel is drawn on: the code's background, or, in a message drawn on
    /// a surface already, the window's (`code_fill`).
    code_fill: Hsla,
    /// The next block is the first of the whole text: it adds no space above it.
    top: bool,
    /// The code blocks drawn plain because their colors are not read yet: their key, language
    /// and code, for the reply to read them off the window's thread (`tint`).
    pub missing: Vec<(u64, String, SharedString)>,
    /// The colors the reply keeps for its own blocks, by key (`tint::key`).
    pub tints: Rc<HashMap<u64, Tints>>,
}

impl Renderer {
    pub fn new(
        theme: Arc<Theme>,
        entity: WeakEntity<Markdown>,
        on_link: Option<LinkHandler>,
        copied: Option<usize>,
    ) -> Self {
        let theme_code_bg = theme.code_bg;
        Self {
            theme,
            entity,
            on_link,
            known: Rc::default(),
            copied,
            highlight: None,
            found: None,
            code_blocks: 0,
            texts: 0,
            scrollers: 0,
            selection: None,
            words: Vec::new(),
            layouts: Vec::new(),
            joint: Joint::Block,
            lead: None,
            missing: Vec::new(),
            tints: Rc::default(),
            code_fill: theme_code_bg,
            top: false,
        }
    }

    /// Draws the commands `known` (read once per document and question) as links.
    pub fn commands(mut self, known: Rc<Vec<String>>) -> Self {
        self.known = known;
        self
    }

    /// Draws code blocks on `fill` (a message's, on its bubble).
    pub fn code_fill(mut self, fill: Hsla) -> Self {
        self.code_fill = fill;
        self
    }

    /// Draws the text from `start` to `end` selected.
    pub fn select(mut self, selection: Option<(Spot, Spot)>) -> Self {
        self.selection = selection;
        self
    }

    /// Lists a piece drawn (its words, its layout); the bytes of it selected, if any.
    fn piece(
        &mut self,
        text: &SharedString,
        layout: &gpui::TextLayout,
        code: Vec<std::ops::Range<usize>>,
    ) -> Option<std::ops::Range<usize>> {
        let ix = self.words.len();
        let selected = self.selection.and_then(|sel| range_in(ix, text, sel));
        self.words.push(PieceText {
            // Shared with the element that draws it: the reply copies it.
            text: text.clone(),
            joint: std::mem::replace(&mut self.joint, Joint::Block),
            lead: self.lead.take(),
            code,
        });
        // Shared with the element: laid out by it, read where the pointer falls.
        self.layouts.push(layout.clone());
        selected
    }

    /// Shows the words `highlight` finds, and tells `found` where the first one is painted.
    pub fn highlight(mut self, highlight: Option<Highlighter>, found: Found) -> Self {
        self.found = highlight.is_some().then_some(found);
        self.highlight = highlight;
        self
    }

    pub fn document(&mut self, blocks: &[Block], body: Body) -> Div {
        let color = match body.tone {
            Tone::Text => self.theme.text,
            Tone::Muted => self.theme.text_muted,
            Tone::Faint => self.theme.text_faint,
        };
        // Paragraphs smaller than a reply's sit closer together.
        let gap = match body.size {
            TextSize::Lg | TextSize::Xl => space::S4,
            TextSize::Xs | TextSize::Sm | TextSize::Md => space::S2,
        };
        let body = TextCtx {
            size: body.size,
            color,
            weight: body.weight,
        };
        self.top = true;
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(gap)
            .text_color(color)
            .font_family(self.theme.font_ui.clone())
            .children(self.blocks(blocks, body))
    }

    fn blocks(&mut self, blocks: &[Block], ctx: TextCtx) -> Vec<AnyElement> {
        blocks.iter().map(|block| self.block(block, ctx)).collect()
    }

    fn block(&mut self, block: &Block, ctx: TextCtx) -> AnyElement {
        // Only the first block of the text, before any nested one, is at its top.
        let first = std::mem::take(&mut self.top);
        match block {
            Block::Paragraph(inline) => self.text_block(inline, ctx),
            Block::Heading { level, content } => self.heading(*level, content, first),
            Block::Code { lang, code, closed } => self.code_block(lang.as_deref(), code, *closed),
            Block::List { start, items } => self.list(*start, items, ctx),
            Block::Quote(blocks) => self.quote(blocks, ctx),
            Block::Rule => div()
                .w_full()
                .h(size::HAIRLINE)
                .when(!first, |d| d.mt(space::S2))
                .mb(space::S2)
                .bg(self.theme.border)
                .into_any_element(),
            Block::Table(table) => self.table(table, ctx),
            Block::Math { nodes, tex } => self.display_math(nodes, tex, ctx.color),
            Block::Diagram { chart, source } => self.diagram(chart, source),
            Block::Changes(changes) => self.changes(changes),
        }
    }

    /// A heading; a large one sets itself apart above it, unless it begins the text.
    fn heading(&mut self, level: u8, content: &Inline, first: bool) -> AnyElement {
        // Weight and color carry the hierarchy; only the first level is larger (AGENTS.md §4).
        let (size, color) = match level {
            1 => (TextSize::Xl, self.theme.text),
            2 | 3 => (TextSize::Lg, self.theme.text),
            _ => (TextSize::Md, self.theme.text_muted),
        };
        let ctx = TextCtx {
            size,
            color,
            weight: FontWeight::SEMIBOLD,
        };
        div()
            .when(level <= 2 && !first, |this| this.pt(space::S2))
            .child(self.text_block(content, ctx))
            .into_any_element()
    }

    fn text_block(&mut self, inline: &Inline, ctx: TextCtx) -> AnyElement {
        div()
            .w_full()
            .text_scale(ctx.size)
            .font_weight(ctx.weight)
            .text_color(ctx.color)
            .cursor_text()
            .child(self.inline(inline, ctx))
            .into_any_element()
    }

    fn inline(&mut self, inline: &Inline, ctx: TextCtx) -> AnyElement {
        let theme = &self.theme;
        // Which of its links are drawn as links: a command only where it is known, else code as
        // written (a few commands to look through, read once per document).
        // Shared: read below while `self` is lent (no copy, a count).
        let known = Rc::clone(&self.known);
        let live = |ix: usize| {
            inline.links.get(ix).is_some_and(|url| {
                url.strip_prefix(COMMAND_LINK)
                    .is_none_or(|cmd| known.iter().any(|k| k == cmd))
            })
        };
        let runs = inline
            .spans
            .iter()
            .map(|span| {
                let mut style = span.style;
                style.link = style.link.filter(|l| live(*l));
                // A command keeps the color of its words: a discreet link, underlined only.
                let command = style
                    .link
                    .is_some_and(|l| inline.links[l].starts_with(COMMAND_LINK));
                let family = if style.code {
                    theme.font_mono.clone()
                } else if style.math {
                    theme.font_math.clone()
                } else {
                    theme.font_ui.clone()
                };
                let mut font = gpui::font(family);
                font.weight = if style.strong {
                    FontWeight::SEMIBOLD
                } else {
                    ctx.weight
                };
                if style.emphasis {
                    font.style = FontStyle::Italic;
                }
                let color = if style.link.is_some() && !command {
                    theme.accent
                } else {
                    ctx.color
                };
                TextRun {
                    len: span.range.len(),
                    font,
                    color,
                    background_color: style.code.then_some(theme.code_inline_bg),
                    underline: style.link.is_some().then(|| gpui::UnderlineStyle {
                        thickness: size::HAIRLINE,
                        color: Some(theme.text_faint),
                        wavy: false,
                    }),
                    strikethrough: style.strike.then_some(StrikethroughStyle {
                        thickness: size::HAIRLINE,
                        color: Some(color),
                    }),
                }
            })
            .collect();
        // The words found here, and where the first one starts.
        let (runs, first) = match &self.highlight {
            Some(find) => {
                let marks = find(&inline.text);
                let first = marks.first().map(|m| m.start);
                (
                    super::found::mark_runs(runs, &marks, theme.search_match),
                    first,
                )
            }
            None => (runs, None),
        };
        let selection_bg = theme.selection;
        // Made once per render: the element draws it, its piece copies it (shared).
        let words = SharedString::from(inline.text.clone());
        let text = StyledText::new(words.clone());
        // Where inline code is, for the copy to leave its pads out (most texts have none, and
        // an empty list allocates nothing).
        let code = inline
            .spans
            .iter()
            .filter(|span| span.style.code)
            .map(|span| span.range.clone())
            .collect();
        let runs = match self.piece(&words, text.layout(), code) {
            Some(selected) => super::found::mark_runs(runs, &[selected], selection_bg),
            None => runs,
        };
        let text = text.with_runs(runs);
        // The text's layout, read where a right press falls: a link there is noted for the
        // context menu of what holds the text.
        let layout = text.layout().clone();
        // Allocated: the ranges drawn as links, a few, once per text that has some.
        let mut links = inline.link_ranges();
        links.retain(|(_, ix)| live(*ix));
        // Counted for every text that has links, drawn or not: a text's id never depends on
        // which commands are known.
        if !inline.links.is_empty() {
            self.texts += 1;
        }
        if links.is_empty() {
            let text = text.into_any_element();
            return match first {
                Some(at) => self.landing(text, at, inline.text.len()),
                None => text,
            };
        }
        // Each link's bytes and address, built once per text and shared by its click and its
        // right press (a few short strings).
        let urls: Rc<[(std::ops::Range<usize>, SharedString)]> = links
            .iter()
            .map(|(range, ix)| (range.clone(), inline.links[*ix].clone().into()))
            .collect();
        // Shared with the right press.
        let pointed = Rc::clone(&urls);
        let on_link = self.on_link.clone();
        // A weak handle: a drag that selected text over a link does not open it.
        let reply = self.entity.clone();
        // Shared with the hover: the address the pointer rests on shows in a tooltip (its
        // builder held by GPUI for the drawing, as the click's is).
        let hovered = Rc::clone(&urls);
        let text = InteractiveText::new(("md-text", self.texts), text)
            .tooltip(move |ix, _, cx| {
                let (_, url) = hovered.iter().find(|(range, _)| range.contains(&ix))?;
                // Shared: the address, for the tooltip's text.
                (!url.starts_with(COMMAND_LINK)).then(|| Tooltip::address(url.clone(), cx))
            })
            .on_click(
                links.into_iter().map(|(range, _)| range).collect(),
                move |ix, window, cx| {
                    let Some((_, url)) = urls.get(ix) else {
                        return;
                    };
                    let (way, left) = RELEASED.get();
                    // Only the left button selects: its click after a drag opens nothing.
                    if left
                        && reply
                            .upgrade()
                            .is_some_and(|md| md.read(cx).has_selection())
                    {
                        return;
                    }
                    match &on_link {
                        Some(handler) => handler(url, way, window, cx),
                        // A command is no address: only a view that knows it takes it.
                        None if url.starts_with(COMMAND_LINK) => {}
                        None => cx.open_url(url),
                    }
                },
            )
            .into_any_element();
        let text = div()
            // A right press is no click: GPUI's interactive text takes a press of any button,
            // and would open the link on its release. The middle button, or Cmd/Ctrl held, opens
            // it the other way (noted before the text hears the release).
            .capture_any_mouse_up(|event, _, cx| {
                if event.button == MouseButton::Right {
                    cx.stop_propagation();
                }
                let way = match event.button == MouseButton::Middle || event.modifiers.secondary() {
                    true => LinkWay::Other,
                    false => LinkWay::Usual,
                };
                RELEASED.set((way, event.button == MouseButton::Left));
            })
            .on_any_mouse_down(move |event, _, cx| {
                if !matches!(event.button, MouseButton::Right | MouseButton::Middle) {
                    return;
                }
                let Ok(ix) = layout.index_for_position(event.position) else {
                    return;
                };
                let link = pointed.iter().find(|(range, _)| range.contains(&ix));
                match (event.button, link) {
                    // A middle click opens a link as a click does (on its release, above): the
                    // press never starts autoscroll.
                    (MouseButton::Middle, Some(_)) => cx.stop_propagation(),
                    // A right press on a command is no link's (no address to open or copy): the
                    // menu of what holds it.
                    (MouseButton::Right, Some((_, url))) if !url.starts_with(COMMAND_LINK) => {
                        // Shared: the address, for the menu.
                        point_at(event.position, Pointed::Link(url.clone()));
                    }
                    _ => {}
                }
            })
            .child(text)
            .into_any_element();
        match first {
            Some(at) => self.landing(text, at, inline.text.len()),
            None => text,
        }
    }

    /// The first text holding a word found, measured where it is painted: its bounds, and how
    /// far into it the word starts (a share of its bytes, for a share of its height), so that a
    /// search lands on the word, not only on its message. Only the first one is measured.
    fn landing(&mut self, text: AnyElement, at: usize, len: usize) -> AnyElement {
        match self.found.take() {
            Some(found) => super::found::landing(found, text, at, len),
            None => text,
        }
    }

    fn code_block(&mut self, lang: Option<&str>, code: &str, closed: bool) -> AnyElement {
        // The index the panel takes, for the scroller's id.
        let ix = self.code_blocks;
        // A share of the theme, read below while `self` is lent.
        let theme = Arc::clone(&self.theme);
        // Shared by the copy button, the right press's note and the text drawn: the block's
        // code, once.
        let source: SharedString = code.to_owned().into();
        let code_text = StyledText::new(source.clone());
        let selected = self.piece(&source, code_text.layout(), Vec::new());
        // Its colors, once it is written whole and they are read; asked for otherwise.
        let lang_name = lang.unwrap_or_default();
        let tints = match closed && !lang_name.is_empty() {
            true => {
                let key = super::tint::key(lang_name, code);
                // A share of the colors: the reply's own, else the app's.
                let kept = self
                    .tints
                    .get(&key)
                    .map(Arc::clone)
                    .or_else(|| super::tint::kept(key));
                if kept.is_none() {
                    // Owned and shared: the reading outlives this frame.
                    self.missing
                        .push((key, lang_name.to_owned(), source.clone()));
                }
                kept
            }
            false => None,
        };
        let styles = super::tint::styles(tints.as_deref().unwrap_or_default(), selected, &theme);
        // The words a search found in the code, and where the first one starts (none, and no
        // allocation, when no search shows).
        let marks = self
            .highlight
            .as_ref()
            .map(|find| find(code))
            .unwrap_or_default();
        let first = marks.first().map(|m| m.start);
        let code_text = code_text.with_highlights(super::found::mark_highlights(
            styles,
            &marks,
            theme.search_match,
        ));
        let mut scroller = div()
            .id(("md-code-scroll", ix))
            .w_full()
            .overflow_x_scroll()
            .px(space::S4)
            .pb(space::S3);
        // The wheel scrolls the page; only a horizontal gesture scrolls the code.
        scroller.style().restrict_scroll_to_axis = Some(true);
        let text = div()
            .font_family(theme.font_mono.clone())
            .text_scale(TextSize::Sm)
            .text_color(theme.text)
            .whitespace_nowrap()
            .cursor_text()
            .child(code_text)
            .into_any_element();
        let text = match first {
            Some(at) => self.landing(text, at, code.len()),
            None => text,
        };
        let body = scroller.child(text).into_any_element();
        self.panel(lang.unwrap_or_default(), source, body)
    }

    /// A code block's panel around `body`: its language, and a button that copies `source`.
    fn panel(&mut self, lang: &str, source: SharedString, body: AnyElement) -> AnyElement {
        let ix = self.code_blocks;
        self.code_blocks += 1;
        let theme = &self.theme;
        let group = SharedString::from(format!("md-code-{ix}"));
        let copied = self.copied == Some(ix);
        let entity = self.entity.clone();
        // Shared with the right press's note.
        let pointed = source.clone();
        let (icon, label) = match copied {
            true => (IconName::Check, strings::word(strings::Word::Copied)),
            false => (IconName::Copy, strings::word(strings::Word::CopyCode)),
        };
        let copy = IconButton::new(("md-copy", ix), icon, label)
            .when(!copied, |button| button.reveal_on_hover(group.clone()))
            .on_click(move |_, window, cx| {
                entity
                    .update(cx, |markdown, cx| {
                        markdown.copy_code(ix, &source, window, cx)
                    })
                    .ok();
            });
        div()
            .group(group)
            .flex()
            .flex_col()
            .w_full()
            .rounded(radius::MD)
            .bg(self.code_fill)
            // A right press here: the menu of what holds the block offers to copy its code.
            .on_mouse_down(MouseButton::Right, move |event, _, _| {
                point_at(event.position, Pointed::Code(pointed.clone()))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(size::CONTROL_MD)
                    .pl(space::S4)
                    .pr(space::S1)
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_muted)
                    // Owned: the label is drawn by its element.
                    .child(lang.to_owned())
                    .child(copy),
            )
            .child(body)
            .into_any_element()
    }

    fn quote(&mut self, blocks: &[Block], ctx: TextCtx) -> AnyElement {
        let ctx = TextCtx {
            color: self.theme.text_muted,
            ..ctx
        };
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .w_full()
            .pl(space::S4)
            .border_l(size::RING)
            .border_color(self.theme.border)
            .children(self.blocks(blocks, ctx))
            .into_any_element()
    }
}
