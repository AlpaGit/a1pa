//! The Usage and Analytics pages in the terminal: what each account has left and its banked
//! resets (spent only once the countdown runs out, Ctrl+Z keeps it), and the year's cells, the
//! period's parts, its models and the conversations that used the most.

use std::time::Duration;

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::lang::Lang;
use alpaa_engine::tally::{Analytics, ConversationShare, DayTotal, ModelShare, Share, Tokens};
use alpaa_engine::timing::Times;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, connector};

/// A ChatGPT account with two banked resets beside the test's Claude account and key.
fn with_resets() -> crate::app::App<crate::app::tests::FakePort> {
    let mut a = app();
    let mut chatgpt = connector(
        "gpt",
        ConnectorKind::ChatgptAccount,
        "ChatGPT travail",
        Some(1.0),
    );
    chatgpt.usage.resets = Some(2);
    a.connectors.push(chatgpt);
    a
}

#[test]
fn usage_lists_what_is_left_and_a_reset_waits_its_countdown() {
    for (l, title, banked, soon) in [
        (
            Lang::En,
            "Usage",
            "2 banked resets",
            "Reset of ChatGPT travail in 5 s",
        ),
        (
            Lang::Fr,
            "Usage",
            "2 resets en réserve",
            "Reset de ChatGPT travail dans 5 s",
        ),
    ] {
        in_lang(l, || {
            let mut a = with_resets();
            a.overlay = Some(Overlay::Usage(crate::app::UsageDialog::default()));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} usage"), &lines);
                assert!(has(&lines, title));
                assert!(has(&lines, "Claude Perso"));
                assert!(has(&lines, banked), "{lines:?}");
            }
            // The ChatGPT account, then Enter: a countdown, nothing spent; Ctrl+Z keeps it.
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 usage countdown"), &lines);
            assert!(has(&lines, soon), "{lines:?}");
            assert_eq!(a.port.count("use reset"), 0);
            a.input(ctrl('z'));
            let later = a.now + Duration::from_secs(6);
            a.tick(later);
            assert_eq!(a.port.count("use reset"), 0, "taken back: nothing spent");
            // Asked again (twice), then a word typed: still spent once its 5 s are up.
            a.input(key(KeyCode::Enter));
            a.input(key(KeyCode::Enter));
            a.input(key(KeyCode::Char('x')));
            let later = a.now + Duration::from_secs(6);
            a.tick(later);
            assert_eq!(a.port.count("use reset gpt"), 1);
            a.tick(later + Duration::from_secs(6));
            assert_eq!(a.port.count("use reset gpt"), 1, "once");
        });
    }
}

fn share(input: u64, read: u64, output: u64, micros: u64) -> Share {
    Share {
        tokens: Tokens {
            input,
            cache_read: read,
            cache_write: 0,
            output,
        },
        micros,
    }
}

#[test]
fn analytics_show_the_year_the_period_and_the_ranking() {
    for (l, top, open) in [
        (
            Lang::En,
            "Conversations that used the most",
            "Plan de migration",
        ),
        (
            Lang::Fr,
            "Conversations qui ont le plus consommé",
            "Plan de migration",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            let today = alpaa_engine::tally::today();
            a.overlay = Some(Overlay::Analytics(crate::app::AnalyticsDialog::default()));
            let s = share(20_000, 1_500_000, 9_000, 1_200_000);
            let data = Analytics {
                today,
                first: alpaa_engine::tally::first_shown(today),
                days: (0..40)
                    .map(|k| DayTotal {
                        day: today - 39 + k,
                        share: share(1_000 * k as u64, 50_000 * (k as u64 % 7), 800, 0),
                    })
                    .collect(),
                from: today - 29,
                to: today,
                total: s,
                by_model: vec![ModelShare {
                    connector: "openai".into(),
                    model: "gpt-6.1-sol".into(),
                    share: s,
                    saved_micros: 2_850_000,
                }],
                top: vec![
                    ConversationShare {
                        id: "b".into(),
                        title: "Plan de migration vers Postgres".into(),
                        trashed: false,
                        share: s,
                        time: Times([1_500_000, 900_000, 300_000, 60_000, 400_000]),
                    },
                    ConversationShare {
                        id: "z".into(),
                        title: String::new(),
                        trashed: false,
                        share: share(10, 10, 10, 0),
                        time: Times::default(),
                    },
                ],
                turns: s,
                saved_micros: 2_850_000,
                time: Times([1_500_000, 900_000, 300_000, 60_000, 400_000]),
                reviews: alpaa_engine::tally::Reviews {
                    started: 4,
                    findings: 6,
                    addressed: 5,
                },
                ..Analytics::default()
            };
            // What the cache saved, under the period's total and on the model's row.
            let saved = alpaa_engine::tally::said::saved_by_cache()
                .replace("{cost}", &crate::texts::dollars(2_850_000));
            let on_row = alpaa_engine::tally::said::saved()
                .replace("{cost}", &crate::texts::dollars(2_850_000));
            a.handle(crate::port::Msg::Analytics(Box::new(data)));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} analytics"), &lines);
                assert!(has(&lines, top), "{lines:?}");
                assert!(has(&lines, "1,5 M") || has(&lines, "1.5 M"), "{lines:?}");
                // Small, the dialog keeps the ranking's row in view, its top scrolled away.
                if w == 120 {
                    assert!(has(&lines, &saved), "{lines:?}");
                    assert!(has(&lines, &on_row), "{lines:?}");
                    // a1pa's reviews of the period, after the agents' time.
                    let reviews = alpaa_engine::tally::said::reviews_title();
                    assert!(has(&lines, reviews), "{lines:?}");
                }
            }
            // The period's agents' time, and the highlighted conversation's part by part.
            let (lines, _) = draw(&mut a, 120, 40);
            let total = alpaa_engine::timing::said::total()
                .replace("{time}", &alpaa_engine::timing::said::duration(3_160_000));
            assert!(has(&lines, &total), "{lines:?}");
            // Each part by its mark and its time.
            assert!(
                has(&lines, "\u{2588} 25 min   \u{2593} 15 min"),
                "{lines:?}"
            );
            // Tab groups by week: asked again.
            let asked = a.port.count("analytics");
            a.input(key(KeyCode::Tab));
            assert_eq!(a.port.count("analytics"), asked + 1);
            // Shift+Tab ranks by time in build and tests: asked again, in that order.
            a.input(key(KeyCode::BackTab));
            assert_eq!(a.port.count("analytics"), asked + 2);
            let last = a.port.calls.borrow().last().cloned().unwrap_or_default();
            assert!(
                last.ends_with("Build"),
                "asked in the order by build: {last}"
            );
            a.input(key(KeyCode::BackTab));
            // Enter opens the conversation highlighted.
            a.input(key(KeyCode::Enter));
            assert!(a.overlay.is_none());
            assert_eq!(a.current.as_deref(), Some("b"), "{open}");
        });
    }
}
