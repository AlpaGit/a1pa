//! Fit the skills block within the model window.

/// Bytes a token holds, an estimate to size what a request carries for a window given in tokens
/// (sizes are bytes: docs/MEMORY.md §1); base64, CJK text or emoji may take fewer.
pub(crate) const TOKEN_BYTES: u64 = 3;

/// The tokens an image takes in a request, an estimate: about its width times its height over
/// 750 (Anthropic's vision page), some 1 600 for an image at its long side's limit.
pub(crate) const IMAGE_TOKENS: u64 = 1_600;

/// The skills block a request sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Skills {
    /// The present skills whole.
    Whole,
    /// The present skills by name, as the offered ones.
    Named,
    Without,
}

/// Prefer the full instructions, then names, within an eighth of the window.
pub(crate) fn capped(context: u64, blocks: [usize; 3], free: u64) -> Skills {
    let cap = (context.saturating_mul(TOKEN_BYTES) / 8).min(free);
    match blocks {
        _ if context == 0 => Skills::Whole,
        [whole, ..] if whole as u64 <= cap => Skills::Whole,
        [_, named, _] if named as u64 <= cap => Skills::Named,
        _ => Skills::Without,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_window_caps_the_skills() {
        assert_eq!(capped(200_000, [10_000, 1_000, 0], u64::MAX), Skills::Whole);
        assert_eq!(capped(8_000, [10_000, 1_000, 0], u64::MAX), Skills::Named);
        assert_eq!(capped(1_000, [10_000, 1_000, 0], u64::MAX), Skills::Without);
        assert_eq!(
            capped(0, [10_000, 1_000, 0], u64::MAX),
            Skills::Whole,
            "a window not known"
        );
    }
}
