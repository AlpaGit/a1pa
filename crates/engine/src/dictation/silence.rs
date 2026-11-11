//! The silences of a recording taken away before it is transcribed, by the voice activity model
//! (Silero): a model given long silences writes slowly, and may write words nobody said. Its
//! file is small and comes with the first speech model fetched; without it, the recording goes
//! whole, as it was heard.

use super::mic::RATE;

/// A frame scored over this is voiced.
const VOICED: f32 = 0.3;
/// Voiced this long, speech begins...
const ONSET_MS: usize = 60;
/// ...kept from this long before its first voiced frame (the word's first sound is quiet).
const BEFORE_MS: usize = 450;
/// Speech goes on this long after its last voiced frame (a breath between words).
const AFTER_MS: usize = 450;
/// A silence taken away leaves this much in its place: two utterances never touch, so their
/// words are not run together.
const GAP_MS: usize = 150;

fn frames(ms: usize, frame: usize) -> usize {
    (ms * RATE as usize / 1000).div_ceil(frame.max(1))
}

/// What of `pcm` is speech, by the model's probability for each frame of `frame` samples (the
/// tail it did not score goes as the frame before it; with no score at all, everything stays):
/// voiced frames that last open speech, with what came just
/// before them, and speech goes on a breath after the last one; a short silence takes the place of
/// each one taken away. A sound too short to open speech at the very end is kept: a word cut by
/// the stop.
pub fn speech(pcm: &[f32], probs: &[f32], frame: usize) -> Vec<f32> {
    let frame = frame.max(1);
    let (onset, before, after) = (
        frames(ONSET_MS, frame),
        frames(BEFORE_MS, frame),
        frames(AFTER_MS, frame),
    );
    // Owned: one flag per frame, read once below.
    let mut keep = vec![false; probs.len()];
    let (mut speaking, mut voiced_for, mut hangover) = (false, 0, 0);
    for (i, p) in probs.iter().enumerate() {
        let voiced = *p > VOICED;
        if !speaking && voiced {
            voiced_for += 1;
            if voiced_for >= onset {
                speaking = true;
                hangover = after;
                voiced_for = 0;
                // From before the first of the voiced frames that opened it.
                keep[(i + 1 - onset).saturating_sub(before)..=i].fill(true);
            }
        } else if speaking && voiced {
            hangover = after;
            keep[i] = true;
        } else if speaking && hangover > 0 {
            hangover -= 1;
            keep[i] = true;
        } else {
            speaking = false;
            voiced_for = 0;
        }
    }
    if voiced_for > 0 {
        let from = probs.len().saturating_sub(1 + before);
        keep[from..].fill(true);
    }
    // Owned: the speech, given to the model.
    let mut out = Vec::with_capacity(pcm.len());
    let mut cut = false;
    for (i, chunk) in pcm.chunks(frame).enumerate() {
        if keep.get(i).or(keep.last()).copied().unwrap_or(true) {
            if cut && !out.is_empty() {
                out.resize(out.len() + GAP_MS * RATE as usize / 1000, 0.0);
            }
            cut = false;
            out.extend_from_slice(chunk);
        } else {
            cut = true;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: usize = 512;

    #[test]
    fn silences_go_and_speech_stays_with_its_edges() {
        let second = RATE as usize;
        // Four seconds: silence, a second of speech, two seconds of silence.
        let pcm: Vec<f32> = (0..4 * second).map(|i| i as f32).collect();
        let n = pcm.len() / FRAME;
        let speech_at = second / FRAME..2 * second / FRAME;
        let probs: Vec<f32> = (0..n)
            .map(|i| if speech_at.contains(&i) { 0.9 } else { 0.05 })
            .collect();
        let kept = speech(&pcm, &probs, FRAME);
        // The second of speech, the breath before it, a breath after it; not the rest.
        let edge = frames(BEFORE_MS, FRAME) * FRAME;
        assert!(kept.len() >= second + edge, "{}", kept.len());
        assert!(kept.len() < second + 3 * edge, "{}", kept.len());
        assert_eq!(kept[0], (speech_at.start * FRAME - edge) as f32);
        // Two utterances far apart: a short silence between them, not the long one.
        let twice: Vec<f32> = (0..n)
            .map(|i| {
                if i < 20 || (70..90).contains(&i) {
                    0.9
                } else {
                    0.05
                }
            })
            .collect();
        let kept = speech(&pcm, &twice, FRAME);
        let gap = GAP_MS * RATE as usize / 1000;
        let zeros = kept
            .windows(gap)
            .filter(|w| w.iter().all(|s| *s == 0.0))
            .count();
        assert_eq!(zeros, 1, "one silence of {gap} samples");
        assert!(kept.len() + 30 * FRAME < pcm.len(), "{}", kept.len());
        // Nothing voiced: nothing kept.
        assert!(speech(&pcm, &vec![0.0; n], FRAME).is_empty());
        // A click shorter than a syllable, alone in the middle: gone.
        let mut click = vec![0.0; n];
        click[n / 2] = 0.9;
        assert!(speech(&pcm, &click, FRAME).is_empty());
        // The same sound as the recording stops: kept, it may be a word cut short.
        let mut last = vec![0.0; n];
        last[n - 1] = 0.9;
        assert!(!speech(&pcm, &last, FRAME).is_empty());
        // The tail the model did not score goes as the frame before it; unscored, all stays.
        assert!(speech(&pcm[..FRAME + 10], &[0.0], FRAME).is_empty());
        assert_eq!(speech(&pcm[..FRAME + 10], &[0.9], FRAME).len(), FRAME + 10);
        assert_eq!(speech(&pcm[..FRAME + 10], &[], FRAME).len(), FRAME + 10);
    }
}
