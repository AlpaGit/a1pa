//! What a turn's request makes room for in a window (docs/MEMORY.md §7, §7.4): its view, coarser
//! where the window cannot hold it, and the skills block before it, whole, then its present
//! skills by name, then none, so that the block never makes a request too long by itself.

/// Bytes a token holds, an estimate to size what a request carries for a window given in tokens
/// (sizes are bytes: docs/MEMORY.md §1); base64, CJK text or emoji may take fewer.
pub(crate) const TOKEN_BYTES: u64 = 3;

/// The tokens an image takes in a request, an estimate: about its width times its height over
/// 750 (Anthropic's vision page), some 1 600 for an image at its long side's limit.
pub(crate) const IMAGE_TOKENS: u64 = 1_600;

/// The bytes a turn's view may take in a context of `tokens`, beside `rest` bytes (all else the
/// request carries: the system prompt, the skills, the turn's state and messages, the tools, the
/// images and PDFs): a quarter of the window stays for the reply and the tool steps. None: the
/// window is not known.
pub(crate) fn view_room(tokens: u64, rest: usize) -> Option<u64> {
    let window = tokens.checked_mul(TOKEN_BYTES).filter(|&w| w > 0)?;
    Some((window - window / 4).saturating_sub(rest as u64 + 64))
}

/// The skills block a request sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Skills {
    /// The present skills whole.
    Whole,
    /// The present skills by name, as the offered ones.
    Named,
    Without,
}

/// Which skills block a request sends, and the room its view gets when the full view does not
/// fit beside it (None: the full view fits, or the window is not known). `fixed`: the bytes the
/// request carries beside the block and the view; `blocks`: each block's length (`Whole`,
/// `Named`, `Without`); `full`: the full view's size; `within`: the size of the coarser view a
/// room gets. The block stays whole while any view fits beside it: a model's block changes from
/// one turn to the next only where its window is that small (docs/MEMORY.md §6).
pub(crate) fn fit(
    context: u64,
    fixed: usize,
    blocks: [usize; 3],
    full: u64,
    mut within: impl FnMut(u64) -> u64,
) -> (Skills, Option<u64>) {
    let order = [Skills::Whole, Skills::Named, Skills::Without];
    let mut chosen = (Skills::Without, None);
    let mut before: Option<usize> = None;
    for (k, skills) in order.into_iter().enumerate() {
        let last = k + 1 == order.len();
        // The same block as the pass before gives the same answer (no present skill to name).
        if !last && before == Some(blocks[k]) {
            continue;
        }
        before = Some(blocks[k]);
        let Some(room) = view_room(context, fixed + blocks[k]) else {
            return (skills, None);
        };
        // No room left at all: the request passes the window even with no view, unless nothing
        // remains to take out.
        let roomy = room > 0 || last;
        if full <= room && roomy {
            return (skills, None);
        }
        chosen = (skills, Some(room));
        if within(room) <= room && roomy {
            return chosen;
        }
    }
    chosen
}

/// The skills block a turn with Smart-Compact off sends in its system prompt, its history
/// summarized when it nears the window: whole while it takes an eighth of the window at most,
/// else by name, else none (`blocks` as `fit` takes them).
pub(crate) fn capped(context: u64, blocks: [usize; 3]) -> Skills {
    let cap = context.saturating_mul(TOKEN_BYTES) / 8;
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

    /// A window of `bytes` for the view and what goes beside it (three quarters, at three bytes
    /// a token), in tokens.
    fn window(bytes: u64) -> u64 {
        (bytes + 64) * 4 / 9
    }

    /// The block stays whole while the full view or a coarser one fits beside it; then the
    /// present skills go by name, then none; a window not known sends the block whole.
    #[test]
    fn the_skills_give_way_only_when_no_view_fits() {
        let blocks = [3_000, 1_000, 0];
        let coarsest = |c: u64| move |_room: u64| c;
        let ctx = window(20_000);
        assert_eq!(
            fit(ctx, 5_000, blocks, 8_000, coarsest(500)),
            (Skills::Whole, None)
        );
        let (s, room) = fit(ctx, 5_000, blocks, 30_000, coarsest(500));
        assert_eq!(s, Skills::Whole, "a coarser view beside the whole block");
        assert!(room.is_some_and(|r| r >= 500));
        let (s, _) = fit(ctx, 5_000, blocks, 30_000, coarsest(13_000));
        assert_eq!(
            s,
            Skills::Named,
            "no view beside it: the present skills by name"
        );
        let (s, _) = fit(ctx, 5_000, blocks, 30_000, coarsest(14_500));
        assert_eq!(s, Skills::Without);
        let (s, _) = fit(window(6_000), 5_500, blocks, 0, coarsest(0));
        assert_eq!(s, Skills::Without, "no room at all beside a block");
        assert_eq!(
            fit(0, 5_000, blocks, 1 << 30, coarsest(0)),
            (Skills::Whole, None)
        );
        // No present skill: the named block is the whole one, weighed once.
        let mut asked = 0;
        let same = [1_000, 1_000, 0];
        let _ = fit(ctx, 5_000, same, 30_000, |_| {
            asked += 1;
            20_000
        });
        assert_eq!(asked, 2, "whole, then none");
    }

    /// Smart-Compact off, the block takes an eighth of the window at most.
    #[test]
    fn a_small_window_caps_the_skills_with_smart_compact_off() {
        assert_eq!(capped(200_000, [10_000, 1_000, 0]), Skills::Whole);
        assert_eq!(capped(8_000, [10_000, 1_000, 0]), Skills::Named);
        assert_eq!(capped(1_000, [10_000, 1_000, 0]), Skills::Without);
        assert_eq!(
            capped(0, [10_000, 1_000, 0]),
            Skills::Whole,
            "a window not known"
        );
    }
}
