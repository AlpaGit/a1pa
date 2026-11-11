//! Where a reply being written can be cut for good, in the terminal's own scrollback
//! (`written`): after its complete blocks, which nothing that follows can change.

/// The length of `text`'s complete blocks: up to the start of its last line that opens a new
/// block after a blank line, outside a code fence, and that cannot go on with the block before
/// it (a quote, a table's row, an indented line or a link's definition could). A list's next item
/// after a blank line counts: its list is loose already, and the caller keeps the cut only if the
/// rendering agrees. 0: none yet.
pub(super) fn stable_len(text: &str) -> usize {
    // The fence open: its mark and how many of them opened it.
    let mut fence: Option<(char, usize)> = None;
    let mut blank_before = false;
    let mut found = 0;
    let mut start = 0;
    while start < text.len() {
        let (line, end, whole) = match text[start..].find('\n') {
            Some(nl) => (&text[start..start + nl], start + nl + 1, true),
            None => (&text[start..], text.len(), false),
        };
        let line = line.trim_end_matches(['\r', ' ', '\t']);
        match fence {
            Some((mark, n)) => {
                if closes(line, mark, n) {
                    fence = None;
                }
                blank_before = false;
            }
            None => {
                if blank_before && opens_alone(line, whole) {
                    found = start;
                }
                fence = opens_fence(line);
                blank_before = line.trim().is_empty();
            }
        }
        start = end;
    }
    found
}

/// A line that starts a block of its own, or a loose list's next item: at the margin, and none of
/// what a quote, a table or a definition goes on with. A line still being written counts once it
/// tells (two characters).
fn opens_alone(line: &str, whole: bool) -> bool {
    if !whole && line.chars().count() < 2 {
        return false;
    }
    match line.chars().next() {
        None | Some(' ' | '\t' | '>' | '|') => false,
        Some('[') => !line.contains("]:"),
        Some(_) => true,
    }
}

/// A code fence a line opens: its mark and how many.
fn opens_fence(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let mark = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = trimmed.chars().take_while(|c| *c == mark).count();
    (n >= 3).then_some((mark, n))
}

/// Whether a line closes the fence opened by `n` marks `mark`.
fn closes(line: &str, mark: char, n: usize) -> bool {
    let trimmed = line.trim_start_matches(' ');
    line.len() - trimmed.len() <= 3
        && trimmed.chars().take_while(|c| *c == mark).count() >= n
        && trimmed.trim_start_matches(mark).trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::stable_len;

    /// A block is cut once a new one starts after its blank line; a quote, an indent or a fence
    /// keeps it open.
    #[test]
    fn complete_blocks_end_where_a_new_block_starts() {
        let two = "First paragraph.\n\nSecond, still";
        assert_eq!(stable_len(two), "First paragraph.\n\n".len());
        // Nothing yet after the blank line, or too little to tell.
        assert_eq!(stable_len("First paragraph.\n\n"), 0);
        assert_eq!(stable_len("One.\n\n-"), 0);
        // A quote, an indent, a definition: what is before them may still change.
        assert_eq!(stable_len("- a\n\n  more of a"), 0);
        assert_eq!(stable_len("Text.\n\n> quoted"), 0);
        assert_eq!(stable_len("Text.\n\n[a]: https://example.com"), 0);
        // A loose list's next item: the items before it are cut (the caller checks the
        // rendering); a list ends where a paragraph at the margin starts.
        assert_eq!(stable_len("- a\n\n- b"), "- a\n\n".len());
        let list = "- a\n- b\n\nAfter the list";
        assert_eq!(stable_len(list), "- a\n- b\n\n".len());
        // Inside a fence, a blank line cuts nothing; once it is closed, it does.
        let code = "```\nlet a = 1;\n\nlet b = 2;\n";
        assert_eq!(stable_len(code), 0);
        let closed = "```\nlet a = 1;\n\nlet b = 2;\n```\n\nThen text";
        assert_eq!(stable_len(closed), closed.len() - "Then text".len());
    }
}
