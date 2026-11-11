//! Dictation in the terminal: while it listens, a few bars of how loud the sound comes before
//! its words on the status line; with no model here, the offer and its key.

use std::time::{Duration, Instant};

use alpaa_engine::lang::Lang;

use super::{draw, has, in_lang, show};
use crate::app::tests_dictation::{alt, dictating, model};

#[test]
fn the_status_line_listens_with_its_meter_and_offers_a_model() {
    for (l, listening, offer) in [
        (Lang::Fr, "À l'écoute", "Alt+D télécharge"),
        (Lang::En, "Listening", "Alt+D downloads"),
    ] {
        in_lang(l, || {
            let dir = tempfile::tempdir().unwrap();
            let mut a = dictating(true, dir.path());
            a.input(alt('d'));
            // The recorded microphone opens on a thread of its own, at once.
            let opening = Instant::now();
            while a.port.dictation.as_ref().unwrap().level() == 0.0
                && opening.elapsed() < Duration::from_secs(5)
            {
                std::thread::yield_now();
            }
            let start = Instant::now();
            for i in 0..5 {
                a.tick(start + Duration::from_millis(80 * i));
            }
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} dictation-listening"), &lines);
                assert!(has(&lines, listening));
                assert!(has(&lines, "\u{2587}") || has(&lines, "\u{2588}"));
            }
            let mut a = dictating(false, dir.path());
            a.input(alt('d'));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} dictation-offer"), &lines);
                assert!(has(&lines, offer));
                if w == 120 {
                    assert!(has(&lines, &model().name));
                }
            }
        });
    }
}
