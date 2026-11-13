//! Texts as models read them: a message's rendering, pages, cuts, and the compaction tasks
//! verbatim (docs/MEMORY.md §2.2, §2.5, §4.2, §4.3).

use alpaa_core::Part;

/// The most bytes a node holds.
pub const NODE: usize = 512;
/// The most characters a model gets in one piece: a page (docs/MEMORY.md §2.5).
pub const CAP: usize = 30_000;
/// A line not summarized yet, as a zoom shows it.
pub const WAIT: &str = "(not summarized yet: zoom it)";
/// A message (or a line) damaged on disk beyond reading: what stands in for it, so that the tree,
/// the views and the turns go on.
pub const LOST: &str = "(unreadable: damaged on disk)";

/// The task's ruler: a ruler, not a sample line (the compactor copied a sample's content).
fn ruler() -> String {
    "-".repeat(NODE)
}

/// Lines with their newlines (and the spaces around them) turned into one space.
///
/// Every run of whitespace holding a newline becomes one space; other whitespace stays as it is.
pub fn flat(text: &str) -> String {
    // Allocated: the line as its caller keeps it, about the text's length.
    let mut out = String::with_capacity(text.len());
    flat_into(&mut out, text);
    out
}

/// `flat(text)` appended to `out`: a view is rendered at each call, its lines written in place.
///
/// Each newline found, the whitespace before it and after it (other newlines too) is its run:
/// the text up to the run goes as it is, then one space. Whitespace with no newline in its run
/// is never touched.
pub fn flat_into(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(nl) = rest.find('\n') {
        out.push_str(rest[..nl].trim_end());
        out.push(' ');
        rest = rest[nl + 1..].trim_start();
    }
    out.push_str(rest);
}

/// A text's first `NODE` bytes, cut where a character ends.
pub fn cut(text: &str) -> &str {
    if text.len() <= NODE {
        return text;
    }
    let mut end = NODE;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Node `part`'s task, before its source (docs/MEMORY.md §4.2).
pub fn task(part: Part) -> String {
    let (a, z) = part.span();
    if part.l == 0 {
        format!(
            "Compaction: compress message {a} into one line of at most {NODE} bytes\n(about 70 words), the length of this ruler:\n{}\n<input>\n",
            ruler()
        )
    } else {
        let n = part.n() / 2;
        format!(
            "Compaction: merge lines {a}+{n} and {b}+{n}, adjacent, into one line of at most\n{NODE} bytes (about 70 words), the length of this ruler:\n{}\n<chat> may hold their messages, {a} to {z}, in more detail: take details\nof them from there too.\n<input>\n",
            ruler(),
            b = a + n,
        )
    }
}

/// Where a compaction's request has its parts, in bytes (docs/MEMORY.md §4.2, §4.3): its view
/// (the blocks up to `</chat>`), its task with its ruler, the source it compresses, and the note
/// after a line too long. Copied: four numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// The view's blocks, the first ones of the request.
    pub view: usize,
    pub task: usize,
    pub source: usize,
    pub note: usize,
}

/// The parts of a compaction's request `blocks`, as `render`, `task` and `over` make them.
pub fn asked(blocks: &[alpaa_core::Block]) -> Asked {
    let view = blocks
        .iter()
        .position(|b| b.text.ends_with("</chat>\n"))
        .map_or(0, |k| k + 1);
    let mut out = Asked {
        view,
        ..Asked::default()
    };
    let mut rest = blocks[view..].iter();
    if let Some(b) = rest.next() {
        // The task ends where its input opens; the source runs on to the end of the block.
        let at = b.text.find(INPUT).map_or(b.text.len(), |k| k + INPUT.len());
        out.task = at;
        out.source = b.text.len() - at;
    }
    out.note = rest.map(|b| b.text.len()).sum();
    out
}

/// Where a task opens the source it compresses.
const INPUT: &str = "<input>\n";

/// The note sent after a line too long, with the blocks of the first try (docs/MEMORY.md §4.3).
pub fn over(line: &str) -> String {
    format!(
        "Too long: your last line for this <input> was {} bytes,\nover the {NODE}-byte limit. Write the whole line again, cutting just\nenough of the least valuable items to fit before this cut:\n{}| ← LIMIT",
        line.len(),
        cut(line)
    )
}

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

/// A text's page from character `at`, and past it where to go on (a zoom's paging).
pub fn page_from(text: &str, at_char: usize) -> String {
    let total = text.chars().count();
    let at = text
        .char_indices()
        .nth(at_char)
        .map_or(text.len(), |(b, _)| b);
    let end = page_end(text, at);
    let end_char = at_char + text[at..end].chars().count();
    let mut out = text[at..end].to_string();
    if end < text.len() {
        out.push_str(&format!(
            "\n[characters {}-{} of {}; go on with at {}]",
            at_char + 1,
            end_char,
            total,
            end_char
        ));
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
    fn flat_joins_lines_with_one_space() {
        assert_eq!(flat("a\nb"), "a b");
        assert_eq!(flat("a  \n   b\n\nc"), "a b c");
        assert_eq!(flat("no newline  "), "no newline  ");
        assert_eq!(flat("x\n"), "x ");
        assert_eq!(flat("two  spaces\nkept"), "two  spaces kept");
        // A run at the start, and one of other whitespace around the newline (a tab, a carriage
        // return, Unicode spaces): one space each.
        assert_eq!(flat("\n a\t\r\n\u{3000}b\u{a0}"), " a b\u{a0}");
    }

    #[test]
    fn cut_respects_characters() {
        let s = "é".repeat(400); // 800 bytes
        let c = cut(&s);
        assert!(c.len() <= NODE && c.len() >= NODE - 1);
        assert!(c.chars().all(|ch| ch == 'é'));
    }

    #[test]
    fn tasks_are_verbatim() {
        let leaf = task(Part::leaf(7));
        assert!(leaf.starts_with("Compaction: compress message 7 into one line of at most 512 bytes\n(about 70 words), the length of this ruler:\n"));
        assert!(leaf.ends_with("\n<input>\n"));
        assert!(leaf.contains(&"-".repeat(512)));
        let merge = task(Part::new(3, 5));
        assert!(merge.starts_with(
            "Compaction: merge lines 40+4 and 44+4, adjacent, into one line of at most\n512 bytes"
        ));
        assert!(merge.contains("<chat> may hold their messages, 40 to 47, in more detail: take details\nof them from there too.\n<input>\n"));
    }

    #[test]
    fn over_note_is_verbatim() {
        let line = "x".repeat(600);
        let note = over(&line);
        assert!(note.starts_with(
            "Too long: your last line for this <input> was 600 bytes,\nover the 512-byte limit."
        ));
        assert!(note.ends_with(&format!("{}| ← LIMIT", "x".repeat(512))));
    }

    /// A compaction's request tells its view, its task, its source and its note apart, as the
    /// build makes it (docs/MEMORY.md §4.3).
    #[test]
    fn a_compaction_says_its_parts() {
        use alpaa_core::Block;
        let merge = task(Part::new(1, 0));
        let mut blocks = vec![
            Block::new("<chat>\n", false),
            Block::new("0+1|a\n1+1|b\n</chat>\n", false),
            Block::new(format!("{merge}0+1|a\n1+1|b\n</input>"), false),
        ];
        let source = "0+1|a\n1+1|b\n</input>".len();
        let want = Asked {
            view: 2,
            task: merge.len(),
            source,
            note: 0,
        };
        assert_eq!(asked(&blocks), want);
        let note = over(&"x".repeat(600));
        blocks.push(Block::new(note.clone(), false));
        assert_eq!(
            asked(&blocks),
            Asked {
                note: note.len(),
                ..want
            }
        );
    }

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
    fn page_from_tells_where_to_go_on() {
        let long = "z".repeat(CAP + 5);
        let first = page_from(&long, 0);
        assert!(first.ends_with(&format!(
            "\n[characters 1-{CAP} of {}; go on with at {CAP}]",
            CAP + 5
        )));
        assert_eq!(page_from(&long, CAP), "z".repeat(5));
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
