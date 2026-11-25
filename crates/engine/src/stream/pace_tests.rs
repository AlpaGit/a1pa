use std::time::{Duration, Instant};

use super::{FRAME, Pace};
use crate::stream::ready_len;

const MS: u64 = FRAME.as_millis() as u64;

/// A reply of agy 1.5.17 (Gemini 4 Neon, no tool), as its chunks came on 2026-11-25: each line
/// its time in ms from the first, then its text.
const AGY: &str = include_str!("bursts_agy.jsonl");

fn agy() -> Vec<(u64, String)> {
    AGY.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn borrowed(chunks: &[(u64, String)]) -> Vec<(u64, &str)> {
    chunks.iter().map(|(t, s)| (*t, s.as_str())).collect()
}

/// What a reader sees: at each frame, its time and how much shows. Frames come as the window
/// draws them: one a frame after text arrives, then one a frame while the pace asks for one.
/// `paced`: through `pace`, else what can show as it comes.
fn frames(pace: &mut Pace, chunks: &[(u64, &str)], paced: bool) -> Vec<(u64, usize)> {
    let start = Instant::now();
    let mut text = String::new();
    let mut seen = Vec::new();
    let mut next = 0;
    let mut frame: Option<u64> = None;
    loop {
        if let Some(&(a, chunk)) = chunks.get(next)
            && frame.is_none_or(|f| a < f)
        {
            text.push_str(chunk);
            next += 1;
            frame.get_or_insert(a + MS);
            continue;
        }
        let Some(at) = frame else {
            return seen;
        };
        let now = start + Duration::from_millis(at);
        let ready = ready_len(&text);
        let shown = if paced { pace.show(&text, now) } else { ready };
        assert!(shown <= ready, "nothing shows before it can");
        assert!(seen.last().is_none_or(|l: &(u64, usize)| l.1 <= shown));
        seen.push((at, shown));
        let next = pace.next_frame(now).filter(|_| paced);
        frame = next.map(|d| at + d.as_millis() as u64);
    }
}

/// The longest a reader waits for more words while the source still writes: between two frames
/// that show more, from the first after `from` to the last chunk.
fn longest_stall(seen: &[(u64, usize)], from: u64, last_chunk: u64) -> u64 {
    let mut stall = 0;
    let mut last_more: Option<u64> = None;
    let mut was = 0;
    for &(at, shown) in seen.iter().filter(|(at, _)| *at <= last_chunk) {
        if shown > was && at >= from {
            if let Some(before) = last_more {
                stall = stall.max(at - before);
            }
            last_more = Some(at);
        }
        was = shown;
    }
    last_more.map_or(stall, |before| stall.max(last_chunk - before))
}

#[test]
fn a_reply_in_bursts_shows_without_stopping_mid_sentence() {
    let owned = agy();
    let chunks = borrowed(&owned);
    let last = chunks.last().unwrap().0;
    let text: String = owned.iter().map(|c| c.1.as_str()).collect();
    // As it comes, words jump a burst at a time, then stop until the next: the bug.
    let plain = frames(&mut Pace::default(), &chunks, false);
    let stall = longest_stall(&plain, chunks[1].0, last);
    assert!(stall >= 250, "{stall}");
    // Paced, they keep coming while the model writes, once its rhythm is seen over two gaps,
    // and all of them a moment after the last burst.
    let mut pace = Pace::default();
    let seen = frames(&mut pace, &chunks, true);
    let stall = longest_stall(&seen, chunks[2].0, last);
    assert!(stall <= 3 * MS, "{stall} {seen:?}");
    let (end, shown) = *seen.last().unwrap();
    assert_eq!(shown, ready_len(&text));
    assert!(end <= last + 400, "{end}");
    // The same bursts handed over in pieces a few ms apart are the same bursts.
    let pieces: Vec<(u64, &str)> = chunks
        .iter()
        .flat_map(|&(t, s)| {
            let cut = s.floor_char_boundary(s.len() / 2);
            [(t, &s[..cut]), (t + 3, &s[cut..])]
        })
        .collect();
    let split = frames(&mut Pace::default(), &pieces, true);
    let stall = longest_stall(&split, chunks[2].0, last);
    assert!(stall <= 3 * MS, "{stall} {split:?}");
    // The next reply of the same source keeps its rhythm: its first burst is revealed too,
    // where a source not known yet shows it at once.
    let next: Vec<(u64, &str)> = chunks[1..4]
        .iter()
        .map(|&(t, s)| (t - chunks[1].0, s))
        .collect();
    let fresh = frames(&mut Pace::default(), &next, true);
    pace.restart();
    let again = frames(&mut pace, &next, true);
    assert!(
        0 < again[0].1 && again[0].1 < fresh[0].1,
        "{again:?} {fresh:?}"
    );
}

#[test]
fn a_steady_stream_shows_as_it_comes() {
    let text = "Une phrase écrite au fil de l'eau, mot après mot, sans jamais attendre. ".repeat(6);
    let words: Vec<&str> = text.split_inclusive(' ').collect();
    // A fast model, a word every 20 ms, and a slow one, a word every 150 ms.
    for every in [20, 150] {
        let chunks: Vec<(u64, &str)> = words
            .iter()
            .enumerate()
            .map(|(k, w)| (every * k as u64, *w))
            .collect();
        assert_eq!(
            frames(&mut Pace::default(), &chunks, true),
            frames(&mut Pace::default(), &chunks, false),
            "a word every {every} ms {:?}",
            frames(&mut Pace::default(), &chunks, true)
        );
    }
}

#[test]
fn a_burst_after_a_long_silence_waits_no_longer_than_the_gap_learned() {
    // Bursts 300 ms apart, then the model thinks for 3 s: the silence is not learned, and the
    // burst after it shows within the gap of the bursts before.
    let prose = "Chaque étape du compilateur vérifie un peu plus que la précédente. ";
    let chunks: Vec<(u64, &str)> = vec![(0, prose), (300, prose), (600, prose), (3600, prose)];
    let seen = frames(&mut Pace::default(), &chunks, true);
    let all = ready_len(&prose.repeat(4));
    let shown_at = seen.iter().find(|(_, s)| *s == all).map(|f| f.0).unwrap();
    // The frame after it came, then the gap and a half, to the frame.
    assert!(shown_at <= 3600 + MS + 300 * 3 / 2 + MS, "{seen:?}");
    assert!(
        seen.iter().any(|&(at, s)| at > 3600 && s < all),
        "the burst is revealed"
    );
}

#[test]
fn a_late_small_burst_never_slows_what_came_before() {
    // A big burst is being revealed when a few words come: the big one still ends when it
    // would have.
    let big = "Le vérificateur compare chaque type à celui qu'attend son contexte, puis il \
               mémorise la réponse pour ne jamais refaire deux fois le même travail ici. ";
    let chunks: Vec<(u64, &str)> = vec![(0, big), (400, big), (800, big), (1000, "Fin. ")];
    let alone = frames(&mut Pace::default(), &chunks[..3], true);
    let with = frames(&mut Pace::default(), &chunks, true);
    let ends = |seen: &[(u64, usize)], len: usize| seen.iter().find(|f| f.1 >= len).unwrap().0;
    let three = ready_len(&big.repeat(3));
    assert!(
        ends(&with, three) <= ends(&alone, three),
        "{with:?} {alone:?} {three}"
    );
}
