//! What of a reply being written can be shown: never half-formed Markdown (AGENTS.md §3,
//! "Streaming"). A section title waits for the content under it; a table's first row waits for
//! its separator, which makes it a table; the line being written shows its whole words, as long
//! as each mark it opens (bold, code, a link, a formula) is closed there. A line that may still
//! turn into a title, a table row, a code fence or a rule shows once it ends. A formula on its own
//! lines (`$$`, `\[`) shows once it is closed. Short lines of text may be a
//! title underlined on the next line ("Title" then "---"): they show once a line shows they are
//! not, and an underlined title waits for its content like any other. Inside a code block, the
//! line being written shows its whole words too. A reply that comes in bursts shows at its pace
//! (`Pace`).

mod pace;
pub use pace::{FRAME, Pace};

/// Lines of text this short may be a title underlined on the next line: they show whole, once a
/// line shows they are not underlined, never as text restyled into a title a moment later. A
/// longer line is prose: its words show as they come.
const TITLE_LEN: usize = 64;

/// The length of the part of `text` that can be shown now. It only grows as `text` grows.
pub fn ready_len(text: &str) -> usize {
    ready_upto(text, text.len())
}

/// What of `known[..upto]` can be shown, `known` being what arrived of the reply (`Pace` reveals
/// a burst a step at a time): as `ready_len` would say had the stream stopped at `upto`, except
/// that the line being cut is judged on all of it that is known. A line known to run past
/// `TITLE_LEN` is prose, whose words show from its start; one known to be no title's underline
/// lets the short lines before it show. It only grows as `upto` grows.
fn ready_upto(known: &str, upto: usize) -> usize {
    let text = &known[..upto];
    let mut ready = 0;
    // A title or a table's first row, waiting for what follows it.
    let mut held = false;
    let mut fence: Option<Fence> = None;
    let mut in_table = false;
    // The line before is text a line of `=` or `-` would underline into a title.
    let mut text_line = false;
    // A list item or a quote goes on over the lines of text after it: none is a title.
    let mut in_block = false;
    // Where the short lines of text held end: held while the next line may still underline
    // them, or go on with them (an underline makes all of a paragraph's lines a title).
    let mut pending: Option<usize> = None;
    // Where a formula on its own lines opened, while it is open: nothing past it shows.
    let mut formula: Option<usize> = None;
    let mut start = 0;
    while let Some(nl) = text[start..].find('\n') {
        let end = start + nl + 1;
        let line = text[start..start + nl].trim_end_matches([' ', '\t', '\r']);
        let underline = fence.is_none() && text_line && is_underline(line);
        let goes_on = fence.is_none() && is_short_text_line(line, in_block);
        // The lines before are not underlined, and this one does not go on with them: they show.
        if let Some(at) = pending.take()
            && !underline
            && !goes_on
        {
            ready = at;
        }
        text_line = false;
        if fence.is_none() {
            // Open, any mark closes it; closed, only one that starts the line opens one (an
            // escaped `\]` in a sentence holds nothing).
            for (at, first) in display_marks(line) {
                formula = match formula {
                    Some(_) => None,
                    None if first => Some(start + at),
                    None => None,
                };
            }
        }
        if let Some(open) = fence {
            if open.closed_by(line) {
                fence = None;
            }
            ready = end;
        } else if let Some(open) = Fence::opened_by(line) {
            fence = Some(open);
            held = false;
            in_table = false;
            in_block = false;
            ready = end;
        } else if underline {
            // A title, underlined: it waits for its content, like any title.
            held = true;
        } else if line.trim().is_empty() {
            // Blank lines under a title keep it waiting for its content.
            if !held {
                ready = end;
            }
            in_table = false;
            in_block = false;
        } else if is_title(line) {
            held = true;
            ready = start;
            in_table = false;
            in_block = false;
        } else if is_table_row(line) && !in_table {
            // The first row: a table only once its separator comes.
            held = true;
            ready = start;
            in_table = true;
        } else {
            held = false;
            in_table = is_table_row(line);
            let lead = line.trim_start_matches(' ');
            if marker_len(lead) > 0 {
                in_block = true;
            }
            text_line = !in_table && !in_block && !is_rule(lead) && line.len() - lead.len() <= 3;
            if text_line && line.len() <= TITLE_LEN {
                pending = Some(end);
            } else {
                ready = end;
            }
        }
        start = end;
    }
    let rest = &text[start..];
    // The line being written, as far as it is known.
    let line = &known[start..];
    let line = line.find('\n').map_or(line, |nl| &line[..nl]);
    if let Some(at) = pending
        && !may_underline(line)
        && !(fence.is_none() && may_go_on(line, in_block))
    {
        ready = at;
    }
    let short_text = fence.is_none() && !in_block && is_short_text(line);
    let ready = match words(rest, fence) {
        Some(n) if !short_text => ready.max(start + n),
        _ => ready,
    };
    match formula {
        Some(at) => ready.min(at),
        None => ready,
    }
}

/// Where a line opens or closes formulas on their own lines (`$$`, `\[`, `\]`), outside its
/// code: one place each, in order, and whether it starts the line (after its indent and a list's
/// or a quote's mark).
fn display_marks(line: &str) -> Vec<(usize, bool)> {
    let lead = line.trim_start_matches([' ', '\t']);
    let first = line.len() - lead.len() + marker_len(lead);
    let bytes = line.as_bytes();
    // A few marks a line at most; none on most lines (no allocation then).
    let mut out = Vec::new();
    let mut code = false;
    let mut i = 0;
    while let Some(&c) = bytes.get(i) {
        let next = bytes.get(i + 1).copied();
        match c {
            b'`' => code = !code,
            _ if code => {}
            b'\\' if matches!(next, Some(b'[' | b']')) => {
                out.push((i, i == first));
                i += 1;
            }
            b'\\' => i += 1,
            b'$' if next == Some(b'$') => {
                out.push((i, i == first));
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// A title's underline: `=` or `-` repeated, indented 3 spaces at most.
fn is_underline(line: &str) -> bool {
    let lead = line.trim_start_matches(' ');
    let Some(mark) = lead.chars().next() else {
        return false;
    };
    line.len() - lead.len() <= 3 && matches!(mark, '=' | '-') && lead.chars().all(|c| c == mark)
}

/// Whether the line being written may still become a title's underline.
fn may_underline(rest: &str) -> bool {
    let lead = rest.trim_start_matches(' ');
    let body = lead.trim_end_matches([' ', '\t', '\r']);
    rest.len() - lead.len() <= 3
        && (body.chars().all(|c| c == '=') || body.chars().all(|c| c == '-'))
}

/// A rule: three marks or more of one of `-`, `*`, `_`, spaces between them.
fn is_rule(lead: &str) -> bool {
    lead.chars().next().is_some_and(|mark| {
        matches!(mark, '-' | '*' | '_')
            && lead.chars().filter(|c| *c == mark).count() >= 3
            && lead.chars().all(|c| c == mark || c == ' ' || c == '\t')
    })
}

/// A whole line of short text, which a paragraph goes on with and an underline makes a title.
fn is_short_text_line(line: &str, in_block: bool) -> bool {
    let lead = line.trim_start_matches(' ');
    !in_block
        && !lead.is_empty()
        && line.len() - lead.len() <= 3
        && line.len() <= TITLE_LEN
        && marker_len(lead) == 0
        && !is_rule(lead)
        && !is_title(line)
        && !is_table_row(line)
        && Fence::opened_by(line).is_none()
}

/// Whether the line being written may still end as short text going on with the lines held:
/// it lets them show only once it is sure to start something else (a list item, a quote, a
/// table row, a heading, a code fence) or to be prose.
fn may_go_on(rest: &str, in_block: bool) -> bool {
    let lead = rest.trim_start_matches(' ');
    let hashes = lead.len() - lead.trim_start_matches('#').len();
    let heading = (1..=6).contains(&hashes) && lead[hashes..].starts_with([' ', '\t']);
    !in_block
        && is_short_text(rest)
        && !lead.starts_with('|')
        && !heading
        && Fence::opened_by(rest).is_none()
}

/// The line being written is text that may still end short: a title, maybe (`TITLE_LEN`).
fn is_short_text(rest: &str) -> bool {
    let lead = rest.trim_start_matches(' ');
    rest.len() - lead.len() <= 3
        && marker_len(lead) == 0
        && rest.trim_end_matches([' ', '\t', '\r']).len() <= TITLE_LEN
}

/// How much of the line being written can show: up to its last whole word, where none of the
/// marks it opened is left open. None: nothing of it yet.
fn words(line: &str, fence: Option<Fence>) -> Option<usize> {
    let lead = line.trim_start_matches([' ', '\t']);
    let first = lead.chars().next()?;
    let indent = line.len() - lead.len();
    // Where the words start: after a list's bullet or number, a quote's mark. A bullet alone
    // would show an empty item.
    let body = indent + marker_len(lead);
    let last_word = |upto: usize| {
        line[..upto]
            .rfind([' ', '\t'])
            .filter(|&at| at > body && !line[body..at].trim().is_empty())
    };
    if let Some(open) = fence {
        // Code is shown as written, but a line that may be the closing fence waits.
        return if first == open.marker {
            None
        } else {
            last_word(line.len())
        };
    }
    // A title, a table row, a fence, an HTML block: decided at the line's end.
    if matches!(first, '#' | '|' | '<') || may_be_fence(lead, first) || may_be_bold_title(lead) {
        return None;
    }
    // A rule, or a title's underline: one mark repeated.
    if matches!(first, '-' | '*' | '_' | '=' | '+')
        && lead.chars().all(|c| c == first || c == ' ' || c == '\t')
    {
        return None;
    }
    let bytes = line.as_bytes();
    let mut marks = Marks::default();
    let mut best = None;
    // From the words on: a list's bullet is no emphasis.
    let mut i = body;
    while let Some(&c) = bytes.get(i) {
        let next = bytes.get(i + 1).copied();
        match c {
            b' ' | b'\t' if marks.closed() && i > body && !line[body..i].trim().is_empty() => {
                best = Some(i);
            }
            // A formula, between `\(` and `\)` or `\[` and `\]`.
            b'\\' if !marks.code && matches!(next, Some(b'(' | b')' | b'[' | b']')) => {
                marks.formula = matches!(next, Some(b'(' | b'['));
                i += 1;
            }
            // An escaped character is plain text.
            b'\\' if !marks.code => i += 1,
            b'`' if !marks.formula => marks.code = !marks.code,
            _ if marks.code => {}
            // A dollar before a digit is a price: it opens nothing (`$20`).
            b'$' if !marks.formula && next.is_some_and(|n| n.is_ascii_digit()) => {}
            // A formula between dollars; `$$` in a line opens and closes one too.
            b'$' => {
                marks.formula = !marks.formula;
                if next == Some(b'$') {
                    i += 1;
                }
            }
            // Inside a formula, the marks of Markdown are its own signs (`a_i * b`).
            _ if marks.formula => {}
            b'*' if next == Some(b'*') => {
                marks.strong = !marks.strong;
                i += 1;
            }
            b'*' => marks.em = !marks.em,
            b'~' if next == Some(b'~') => {
                marks.strike = !marks.strike;
                i += 1;
            }
            // Inside a word (snake_case, créé_par), an underscore is a letter.
            b'_' => {
                let inner = line[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric)
                    && line[i + 1..]
                        .chars()
                        .next()
                        .is_some_and(char::is_alphanumeric);
                if !inner {
                    marks.under = !marks.under;
                }
            }
            b'[' => marks.brackets += 1,
            b']' => {
                marks.brackets = marks.brackets.saturating_sub(1);
                if next == Some(b'(') {
                    marks.target = true;
                    i += 1;
                }
            }
            b')' => marks.target = false,
            // A tag or an autolink, not a comparison ("a < b").
            b'<' if next.is_some_and(|n| n.is_ascii_alphabetic() || n == b'/') => {
                marks.angle = true
            }
            b'>' => marks.angle = false,
            _ => {}
        }
        i += 1;
    }
    best
}

/// Whether a line starting with `` ` `` or `~` is or may still become a code fence (or a
/// double-backtick inline span whose closing `words` does not pair).
fn may_be_fence(lead: &str, first: char) -> bool {
    if !matches!(first, '`' | '~') {
        return false;
    }
    let n = lead.len() - lead.trim_start_matches(first).len();
    n >= 3 || n == lead.len() || (first == '`' && n == 2)
}

/// Whether a line starting with `**` may still end as a bold-only title (`is_title`).
fn may_be_bold_title(lead: &str) -> bool {
    let Some(rest) = lead.strip_prefix("**") else {
        return false;
    };
    let Some((_, tail)) = rest.split_once("**") else {
        return true;
    };
    let tail = tail.strip_prefix('*').unwrap_or(tail);
    let after = tail.strip_prefix(':').unwrap_or(tail);
    after.trim_matches([' ', '\t', '\r']).is_empty()
}

/// The length of a list's bullet or number, or a quote's mark, with the space after it.
fn marker_len(lead: &str) -> usize {
    if ["- ", "* ", "+ ", "> "].iter().any(|m| lead.starts_with(m)) {
        return 2;
    }
    let digits = lead.len() - lead.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = &lead[digits..];
    if (1..=9).contains(&digits) && (rest.starts_with(". ") || rest.starts_with(") ")) {
        digits + 2
    } else {
        0
    }
}

/// The inline marks a line left open, so far.
#[derive(Default)]
struct Marks {
    code: bool,
    strong: bool,
    em: bool,
    strike: bool,
    under: bool,
    brackets: usize,
    target: bool,
    angle: bool,
    formula: bool,
}

impl Marks {
    fn closed(&self) -> bool {
        !(self.code
            || self.formula
            || self.strong
            || self.em
            || self.strike
            || self.under
            || self.target
            || self.angle)
            && self.brackets == 0
    }
}

/// An open code block: its marker and indentation.
#[derive(Clone, Copy)]
struct Fence {
    marker: char,
    len: usize,
    indent: usize,
}

impl Fence {
    fn opened_by(line: &str) -> Option<Fence> {
        let indent = line.len() - line.trim_start_matches(' ').len();
        let rest = &line[indent..];
        let marker = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
        let len = rest.len() - rest.trim_start_matches(marker).len();
        (len >= 3).then_some(Fence {
            marker,
            len,
            indent,
        })
    }

    /// A closing fence is only its marker, at least as long, indented at most 3 spaces more.
    fn closed_by(&self, line: &str) -> bool {
        let indent = line.len() - line.trim_start_matches(' ').len();
        let rest = &line[indent..];
        let len = rest.len() - rest.trim_start_matches(self.marker).len();
        len >= self.len && len == rest.len() && indent <= self.indent + 3
    }
}

/// A heading, or a line that is only bold text (a title the way models often write one).
fn is_title(line: &str) -> bool {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return false;
    }
    let rest = &line[indent..];
    let hashes = rest.len() - rest.trim_start_matches('#').len();
    if (1..=6).contains(&hashes) {
        return rest[hashes..].is_empty() || rest[hashes..].starts_with([' ', '\t']);
    }
    let bold = rest.strip_suffix(':').unwrap_or(rest);
    bold.len() > 4
        && bold.starts_with("**")
        && bold.ends_with("**")
        && !bold[2..bold.len() - 2].contains("**")
}

fn is_table_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
