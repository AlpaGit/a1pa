//! The focus guard (AGENTS.md §3, "Focus"): nothing that appears on its own takes the focus or
//! the Enter key from someone who typed in the last 1.5 s. What would land in their field on its
//! own (a message the engine gives back) waits until they pause, kept in the draft meanwhile so
//! it is never lost, and never rides along with the Enter they were about to press.

use std::time::{Duration, Instant};

/// How long after a keystroke the user still counts as typing.
pub const TYPING: Duration = Duration::from_millis(1500);

/// How much longer the user counts as typing at `now`; None once they paused (or never typed).
pub fn typing_for(typed_at: Option<Instant>, now: Instant) -> Option<Duration> {
    let since = now.saturating_duration_since(typed_at?);
    TYPING.checked_sub(since).filter(|left| !left.is_zero())
}

/// A draft made of text given back, then what the field holds: the order the app gives it
/// (what no model got comes first, what was typed since after it).
pub fn join(back: &str, field: &str) -> String {
    if field.trim().is_empty() {
        back.to_string()
    } else {
        format!("{back}\n\n{field}")
    }
}

/// What `merged` holds in front of `field`, as `join` put it there: the text given back. None
/// when nothing came back, or when `merged` is not `field` with text in front of it.
pub fn given_back<'a>(merged: &'a str, field: &str) -> Option<&'a str> {
    if merged == field {
        return None;
    }
    let back = if field.trim().is_empty() {
        merged
    } else {
        merged.strip_suffix(field)?.strip_suffix("\n\n")?
    };
    Some(back).filter(|b| !b.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_lasts_one_and_a_half_seconds_after_a_keystroke() {
        let t = Instant::now();
        assert_eq!(typing_for(None, t), None);
        assert_eq!(typing_for(Some(t), t), Some(TYPING));
        assert_eq!(
            typing_for(Some(t), t + Duration::from_millis(1000)),
            Some(Duration::from_millis(500))
        );
        assert_eq!(typing_for(Some(t), t + TYPING), None);
        assert_eq!(typing_for(Some(t), t + Duration::from_secs(9)), None);
        // A keystroke stamped after `now` (two clocks read in turn): still typing, never a panic.
        assert_eq!(
            typing_for(Some(t + Duration::from_millis(5)), t),
            Some(TYPING)
        );
    }

    #[test]
    fn text_given_back_is_told_from_what_was_typed() {
        for (back, field) in [
            ("queued one\n\nqueued two", "half typed"),
            ("lost", ""),
            ("lost", "  \n"),
            ("a\n\n", "b"),
            ("same", "same"),
        ] {
            let merged = join(back, field);
            assert_eq!(given_back(&merged, field), Some(back), "{back:?} {field:?}");
        }
        // Nothing came back, or the field is not at the end of the draft.
        assert_eq!(given_back("typed", "typed"), None);
        assert_eq!(given_back("", ""), None);
        assert_eq!(given_back("other text", "typed"), None);
        assert_eq!(given_back("back typed", "typed"), None);
    }
}
