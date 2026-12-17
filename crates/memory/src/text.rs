//! Journal paging and tool output.

/// Maximum number of characters per page.
pub const CAP: usize = 30_000;
/// Placeholder for a damaged message.
pub const LOST: &str = "(unreadable: damaged on disk)";

/// Where the page of `text` starting at byte `at` ends: `CAP` characters on, after its last
/// newline if it has one, else where a character ends.
pub fn page_end(text: &str, at: usize) -> usize {
    let rest = &text[at..];
    match rest.char_indices().nth(CAP) {
        None => text.len(),
        Some((limit, _)) => match rest[..limit].rfind('\n') {
            Some(nl) => at + nl + 1,
            None => at + limit,
        },
    }
}

/// A text in pages of at most `CAP` characters; an empty text is one empty page.
pub fn pages(text: &str) -> Vec<&str> {
    // Callers need the page count to align images, the pages borrow the original text.
    let mut out = Vec::new();
    let mut at = 0;
    loop {
        let end = page_end(text, at);
        out.push(&text[at..end]);
        at = end;
        if at >= text.len() {
            break;
        }
    }
    out
}

/// A tool's output clipped to its head (`CAP / 2` characters) and its tail (`CAP / 2 − 64`, room
/// for the note), with `\n[... N characters cut ...]\n` between them (docs/MEMORY.md §2.5).
pub fn clip_output(text: &str) -> String {
    let total = text.chars().count();
    if total <= CAP {
        return text.to_string();
    }
    let (head, tail) = (CAP / 2, CAP / 2 - 64);
    let head_text: String = text.chars().take(head).collect();
    let tail_text: String = text.chars().skip(total - tail).collect();
    format!(
        "{head_text}\n[... {} characters cut ...]\n{tail_text}",
        total - head - tail
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_cut_after_a_newline_or_a_character() {
        let short = "hello";
        assert_eq!(pages(short), vec!["hello"]);
        assert_eq!(pages(""), vec![""]);
        let long = format!("{}\n{}", "a".repeat(20_000), "b".repeat(20_000));
        let p = pages(&long);
        assert_eq!(p.len(), 2);
        assert!(p[0].ends_with('\n'));
        assert_eq!(p.concat(), long);
        let solid = "é".repeat(CAP + 10);
        let p = pages(&solid);
        assert_eq!(p[0].chars().count(), CAP);
        assert_eq!(p.concat(), solid);
    }

    #[test]
    fn outputs_keep_head_and_tail() {
        let long = format!("{}{}", "h".repeat(40_000), "t".repeat(40_000));
        let c = clip_output(&long);
        let (head, rest) = c.split_once('\n').unwrap();
        let (note, tail) = rest.split_once('\n').unwrap();
        assert_eq!(head, "h".repeat(CAP / 2));
        assert_eq!(tail, "t".repeat(CAP / 2 - 64));
        assert_eq!(
            note,
            format!("[... {} characters cut ...]", 80_000 - CAP + 64)
        );
        assert!(c.chars().count() <= CAP);
        let short = "x".repeat(CAP);
        assert_eq!(clip_output(&short), short);
    }
}
