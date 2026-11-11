//! A reply that opens with a `<think>` block (models served as they are, whose server leaves
//! their thoughts in the text): what is inside goes to the thoughts, never into the reply nor
//! the log (docs/MEMORY.md §2.5). Read as it streams, whatever the pieces split.

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

/// Where a reply stands on the block that may open it.
#[derive(Debug, Default)]
pub(crate) enum Think {
    /// Nothing but blanks yet, or the start of what may be `<think>`: held until it tells.
    #[default]
    Start,
    /// Inside the block: what may be the start of `</think>` is held.
    In,
    /// Between the block and the reply: blanks, no part of either.
    Gap,
    /// The reply itself.
    Out,
}

/// What a piece of the reply holds: thought and text, in that order.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Split {
    pub thought: String,
    pub text: String,
}

/// The longest end of `s` that starts `tag`, at a character boundary: what to hold back.
fn partial(s: &str, tag: &str) -> usize {
    (1..tag.len().min(s.len() + 1))
        .rev()
        .find(|&n| s.is_char_boundary(s.len() - n) && tag.starts_with(&s[s.len() - n..]))
        .unwrap_or(0)
}

impl Think {
    /// Reads a piece; `held` keeps what it cannot tell yet (the caller's buffer, reused).
    pub(crate) fn push(&mut self, held: &mut String, piece: &str) -> Split {
        let mut out = Split::default();
        held.push_str(piece);
        loop {
            match self {
                Think::Start => {
                    let lead = held.trim_start();
                    if lead.starts_with(OPEN) {
                        let at = held.len() - lead.len() + OPEN.len();
                        held.drain(..at);
                        *self = Think::In;
                    } else if OPEN.starts_with(lead) {
                        return out;
                    } else {
                        *self = Think::Out;
                    }
                }
                Think::In => match held.find(CLOSE) {
                    Some(at) => {
                        out.thought.push_str(&held[..at]);
                        held.drain(..at + CLOSE.len());
                        *self = Think::Gap;
                    }
                    None => {
                        let keep = partial(held, CLOSE);
                        out.thought.push_str(&held[..held.len() - keep]);
                        held.drain(..held.len() - keep);
                        return out;
                    }
                },
                Think::Gap => {
                    let lead = held.len() - held.trim_start().len();
                    held.drain(..lead);
                    if held.is_empty() {
                        return out;
                    }
                    *self = Think::Out;
                }
                Think::Out => {
                    out.text.push_str(held);
                    held.clear();
                    return out;
                }
            }
        }
    }

    /// The stream ended: what was held goes where it stood.
    pub(crate) fn finish(&mut self, held: &mut String) -> Split {
        let mut out = Split::default();
        match self {
            Think::In => out.thought.push_str(held),
            Think::Start | Think::Gap | Think::Out => out.text.push_str(held),
        }
        held.clear();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pieces: &[&str]) -> Split {
        let (mut think, mut held) = (Think::default(), String::new());
        let mut all = Split::default();
        for p in pieces {
            let s = think.push(&mut held, p);
            all.thought.push_str(&s.thought);
            all.text.push_str(&s.text);
        }
        let s = think.finish(&mut held);
        all.thought.push_str(&s.thought);
        all.text.push_str(&s.text);
        all
    }

    #[test]
    fn a_block_split_anywhere_goes_to_the_thoughts() {
        let want = Split {
            thought: "plan é".into(),
            text: "Hello.".into(),
        };
        assert_eq!(read(&["<think>plan é</think>\n\nHello."]), want);
        assert_eq!(
            read(&["\n<thi", "nk>pla", "n é</th", "ink>", "\nHel", "lo."]),
            want
        );
    }

    #[test]
    fn a_reply_without_a_block_is_left_as_it_is() {
        let text = |t: &str| Split {
            thought: String::new(),
            text: t.into(),
        };
        assert_eq!(read(&["<", "b>bold</b>"]), text("<b>bold</b>"));
        assert_eq!(read(&["I <think> so"]), text("I <think> so"));
        assert_eq!(read(&["<thi"]), text("<thi"), "a reply cut short keeps it");
        assert_eq!(
            read(&["<think>never closed"]),
            Split {
                thought: "never closed".into(),
                text: String::new()
            }
        );
    }
}
