//! Code and link actions shared by the conversation and its side question.

use alpaa_ui::{IconName, MenuEntry, MenuItem, Pointed};
use gpui::{App, ClipboardItem, SharedString, Window};

use crate::strings as s;

/// The keyboard can reach every code block and link of the answer it focused. Parsed only when
/// its menu opens, never during layout; the model and options are those of the rendered reply.
pub(crate) fn targets(source: &str) -> Vec<Pointed> {
    use alpaa_ui::markdown::model::{Block, Inline};
    fn inline(i: &Inline, out: &mut Vec<Pointed>) {
        for url in &i.links {
            if !url.starts_with(alpaa_ui::markdown::COMMAND_LINK) {
                // Owned by the menu, past this temporary parsed document.
                out.push(Pointed::Link(url.to_owned().into()));
            }
        }
    }
    fn walk(blocks: &[Block], out: &mut Vec<Pointed>) {
        for block in blocks {
            match block {
                Block::Paragraph(i) | Block::Heading { content: i, .. } => inline(i, out),
                Block::Code { code, .. }
                | Block::Math { tex: code, .. }
                | Block::Diagram { source: code, .. } => {
                    // Owned by the menu, as above; the keyboard copies the same source as a press.
                    out.push(Pointed::Code(code.to_owned().into()));
                }
                Block::Quote(blocks) => walk(blocks, out),
                Block::List { items, .. } => {
                    for item in items {
                        walk(&item.blocks, out);
                    }
                }
                Block::Table(table) => {
                    for i in table.head.iter().chain(table.rows.iter().flatten()) {
                        inline(i, out);
                    }
                }
                // A file's changed lines are no reply's: a reply's source never reads as one.
                Block::Rule | Block::Changes(_) => {}
            }
        }
    }
    // Allocated only for the opened menu; borrowing the temporary document cannot outlive it.
    let document = alpaa_ui::markdown::parse::Document::parse(source);
    let mut out = Vec::new();
    walk(&document.blocks, &mut out);
    out
}

/// What a code block or a link offers wherever the reply is drawn. Copied: an item keeps its
/// small action value after the menu's list has been consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextAction {
    CopyCode,
    OpenLink,
    CopyLink,
}

/// A selection has its own actions and takes precedence over a link or code block.
pub(crate) fn actions(pointed: &Pointed) -> &'static [TextAction] {
    use TextAction::*;
    match pointed {
        Pointed::Code(_) => &[CopyCode],
        Pointed::Link(_) => &[OpenLink, CopyLink],
        Pointed::Selection(_) => &[],
    }
}

/// One item owns a share of its text until selected; opening follows the caller's browser path.
pub(crate) fn entry(
    action: TextAction,
    text: SharedString,
    detail: bool,
    open: impl Fn(&str, &mut Window, &mut App) + 'static,
) -> MenuEntry {
    let (label, icon) = match action {
        TextAction::CopyCode => (
            alpaa_ui::strings::word(alpaa_ui::strings::Word::CopyCode),
            IconName::Copy,
        ),
        TextAction::OpenLink => (s::menu_open_link(), IconName::ExternalLink),
        TextAction::CopyLink => (s::menu_copy_link(), IconName::Link),
    };
    let item = MenuItem::new(label).icon(icon);
    let item = if detail {
        // Owned by the keyboard item's label; only the first code line distinguishes its target.
        item.detail(text.lines().next().unwrap_or("").to_owned())
    } else {
        item
    };
    item.on_select(move |window, cx| match action {
        TextAction::OpenLink => open(&text, window, cx),
        TextAction::CopyCode | TextAction::CopyLink => {
            // Owned by the clipboard; the menu's shared text cannot be borrowed by it.
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        }
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyboard_menu_reaches_nested_code_and_links() {
        let found = targets(
            "> [quoted](https://example.org/q)\n\n- [listed](https://example.org/l)\n\n```rust\nfn ready() {}\n```\n\n| Link |\n| --- |\n| [cell](https://example.org/t) |\n",
        );
        assert_eq!(
            found,
            vec![
                Pointed::Link("https://example.org/q".into()),
                Pointed::Link("https://example.org/l".into()),
                Pointed::Code("fn ready() {}".into()),
                Pointed::Link("https://example.org/t".into()),
            ]
        );
    }
}
