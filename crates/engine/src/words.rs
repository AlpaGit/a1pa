//! Words shown as they came (a provider's, the system's), in the interface's typography. The
//! window and the terminal show them through `plain`; the phone's page runs the same rule
//! (`clean` in `web/ui.js`).

/// The writing rule of a prompt whose answer is shown as written (a title, a commit message):
/// the characters AGENTS.md §4 bans, named in words, so the model does not write them in the
/// first place. A macro, for the prompts' `concat!`.
macro_rules! plain_writing {
    () => {
        "Write plain words and punctuation: no em or en dash, no bullet character, no arrow \
         between two ideas, no emoji or decorative symbol, no status circle."
    };
}
pub(crate) use plain_writing;

/// What a separator banned from the interface (AGENTS.md §4) stands for.
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    /// A middle dot or a bullet between two phrases.
    Dot,
    /// An em dash: a pause.
    Dash,
    /// An en dash: a range between numbers, a pause elsewhere.
    Range,
}

fn mark(c: char) -> Option<Mark> {
    match u32::from(c) {
        // Middle dot, bullet, bullet operator.
        0xB7 | 0x2022 | 0x2219 => Some(Mark::Dot),
        // Em dash, horizontal bar.
        0x2014 | 0x2015 => Some(Mark::Dash),
        // Figure dash, en dash.
        0x2012 | 0x2013 => Some(Mark::Range),
        _ => None,
    }
}

/// `text` without the separators banned from the interface (AGENTS.md §4) that providers put
/// in their words:
/// - at the start of a line, one is a list's mark, a hyphen;
/// - inside a word, a dot is a space, an em dash a comma, an en dash a hyphen;
/// - between phrases, one ends a sentence before a capital letter (an en dash never does) and is
///   a comma before anything else; after punctuation, or with nothing after it on its line, it
///   goes; an en dash between two numbers is a hyphen ("9:00-17:00").
pub fn plain(text: &str) -> String {
    plain_text(text)
}

/// The system's words for `e`, as a line the user reads: without the code the system adds
/// (" (os error 5)"), and plain (`plain`).
pub fn system(e: &std::io::Error) -> String {
    // Owned: the words, once per failure.
    let text = e.to_string();
    let text = match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => &text[..at],
        _ => text.as_str(),
    };
    plain(text)
}

fn plain_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        let Some(m) = mark(c) else {
            out.push(c);
            continue;
        };
        let next = rest.peek().copied();
        let spaced_after = next == Some(' ');
        let head = out.trim_end_matches(' ');
        if head.is_empty() || head.ends_with('\n') {
            out.push('-');
            if !spaced_after {
                out.push(' ');
            }
            continue;
        }
        if !out.ends_with(' ') && !spaced_after && next.is_some_and(|n| !n.is_whitespace()) {
            match m {
                Mark::Dot => out.push(' '),
                Mark::Dash => out.push_str(", "),
                Mark::Range => out.push('-'),
            }
            continue;
        }
        let after = if spaced_after {
            rest.clone().nth(1)
        } else {
            next
        };
        out.truncate(out.trim_end_matches(' ').len());
        let before = out.chars().last();
        if m == Mark::Range
            && before.is_some_and(|b| b.is_ascii_digit())
            && after.is_some_and(|a| a.is_ascii_digit())
        {
            out.push('-');
            if spaced_after {
                rest.next();
            }
            continue;
        }
        let end = after.is_none_or(|a| a == '\n' || a == '\r');
        if end || before.is_some_and(|b| ".,;:!?".contains(b)) {
            if !end && !spaced_after {
                out.push(' ');
            }
            continue;
        }
        let capital = m != Mark::Range && after.is_some_and(char::is_uppercase);
        out.push(if capital { '.' } else { ',' });
        if !spaced_after {
            out.push(' ');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_separator_between_phrases_reads_as_punctuation() {
        assert_eq!(
            plain("Invalid API key \u{b7} Please run /login"),
            "Invalid API key. Please run /login"
        );
        assert_eq!(
            plain("You've hit your weekly limit \u{b7} resets Mon 9am"),
            "You've hit your weekly limit, resets Mon 9am"
        );
        assert_eq!(
            plain("5-hour limit reached \u{2219} resets 6pm"),
            "5-hour limit reached, resets 6pm"
        );
        assert_eq!(
            plain("Overloaded \u{2014} Try again"),
            "Overloaded. Try again"
        );
        assert_eq!(
            plain("Overloaded \u{2013} try again"),
            "Overloaded, try again"
        );
        assert_eq!(
            plain("Panne \u{b7} \u{c9}tat inconnu"),
            "Panne. \u{c9}tat inconnu"
        );
        assert_eq!(plain("busy \u{2014}retry"), "busy, retry");
        assert_eq!(plain("busy\u{2014} retry"), "busy, retry");
    }

    #[test]
    fn a_separator_with_nothing_to_join_goes() {
        assert_eq!(plain("Overloaded \u{2014}"), "Overloaded");
        assert_eq!(plain("Overloaded \u{2014}\nRetry"), "Overloaded\nRetry");
        assert_eq!(plain("Done. \u{b7} Next"), "Done. Next");
        assert_eq!(plain("Done.\u{b7}Next"), "Done. Next");
    }

    #[test]
    fn a_separator_starting_a_line_is_a_list_mark() {
        assert_eq!(plain("\u{2022} one\n\u{2022} two"), "- one\n- two");
        assert_eq!(plain("  \u{2014} note"), "  - note");
        assert_eq!(plain("\u{2022}one"), "- one");
    }

    #[test]
    fn a_separator_inside_a_word_keeps_the_words_apart() {
        assert_eq!(plain("a\u{b7}b"), "a b");
        assert_eq!(plain("busy\u{2014}retry"), "busy, retry");
        assert_eq!(plain("3\u{2013}5 minutes"), "3-5 minutes");
    }

    #[test]
    fn an_en_dash_between_numbers_stays_a_range() {
        assert_eq!(plain("open 9:00 \u{2013} 17:00"), "open 9:00-17:00");
        assert_eq!(plain("Mon 9am \u{2013} Tue 9am"), "Mon 9am, Tue 9am");
    }

    #[test]
    fn other_words_stay_as_they_are() {
        let words = "Request rejected (429): try again in 3 s, l'\u{e9}t\u{e9}\u{2026}";
        assert_eq!(plain(words), words);
    }
}
