//! Text selected in a reply, quoted in the message being written: each line behind `> ` (the
//! Markdown every model reads as a quote), at the caret, set apart from what is around it by a
//! blank line; nothing written is replaced, and the focus goes to the field.

use gpui::{Context, Window};

use super::Composer;

impl Composer {
    /// Quotes `text` at the caret (after what is selected, which stays), the focus in the field.
    pub fn quote(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.input.read(cx);
        let at = field.selection().end;
        // What is before the caret as it is sent, a folded paste's own end included.
        let inserted = quoted(&field.full_before(at), text);
        self.focus(window, cx);
        self.input
            .update(cx, |i, cx| i.insert_at(at, &inserted, cx));
    }
}

/// What goes in after `before`: `text` as a quote, a blank line before it unless it starts the
/// field or a paragraph, and one after it, where the caret is left to write.
pub fn quoted(before: &str, text: &str) -> String {
    let text = text.trim_matches('\n');
    // Built once per quote: the text the field takes.
    let mut out = String::with_capacity(text.len() + text.len() / 16 + 8);
    if !before.is_empty() && !before.ends_with("\n\n") {
        out.push_str(if before.ends_with('\n') { "\n" } else { "\n\n" });
    }
    for (ix, line) in text.lines().enumerate() {
        if ix > 0 {
            out.push('\n');
        }
        out.push('>');
        if !line.is_empty() {
            out.push(' ');
            out.push_str(line);
        }
    }
    out.push_str("\n\n");
    out
}

#[cfg(test)]
mod tests {
    use super::quoted;

    /// A quote is set apart from what is written before it, each of its lines behind `> ` (an
    /// empty line behind `>` alone), and the caret is left after a blank line.
    #[test]
    fn a_quote_is_set_apart_and_marked_line_by_line() {
        assert_eq!(quoted("", "one\n\ntwo"), "> one\n>\n> two\n\n");
        assert_eq!(quoted("Look:", "x"), "\n\n> x\n\n");
        assert_eq!(quoted("Look:\n", "x"), "\n> x\n\n");
        assert_eq!(quoted("Look:\n\n", "\nx\n"), "> x\n\n");
    }
}
