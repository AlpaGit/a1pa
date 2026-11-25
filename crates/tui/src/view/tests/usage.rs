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

/// A Google account's groups, their long names a space at least from their bars, and the
/// Antigravity agent shown while at its limit, with when it is back.
#[test]
fn usage_shows_a_google_accounts_groups_and_an_agent_at_its_limit() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let mut google = connector("g", ConnectorKind::GoogleAccount, "Google", None);
        for (name, used) in [("five_hour_gemini", 0.03), ("five_hour_3p", 0.0)] {
            let w = alpaa_engine::usage::Window {
                used,
                resets_at: None,
                seen_at: a.now_ms,
            };
            google.usage.windows.insert(name.into(), w);
        }
        let mut agent = connector("ag", ConnectorKind::Agent, "Antigravity", None);
        agent.limited = Some(a.now_ms + (5 * 24 + 6) * 3_600_000);
        a.connectors.extend([google, agent]);
        a.overlay = Some(Overlay::Usage(crate::app::UsageDialog::default()));
        let (lines, _) = draw(&mut a, 120, 40);
        show("Fr 120x40 usage google", &lines);
        assert!(has(&lines, "Claude et GPT, 5 heures "), "{lines:?}");
        assert!(
            has(&lines, "Limite atteinte, de retour dans 5 j 6 h"),
            "{lines:?}"
        );
    });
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
                paid_micros: 400_000,
                unpriced: true,
                by_model: vec![
                    ModelShare {
                        connector: "openai".into(),
                        model: "gpt-6.1-sol".into(),
                        share: s,
                        paid_micros: 400_000,
                        unpriced: false,
                        saved_micros: 2_850_000,
                    },
                    ModelShare {
                        connector: "ollama".into(),
                        model: "qwen3-30b-a3b".into(),
                        share: share(50_000, 0, 5_000, 0),
                        paid_micros: 0,
                        unpriced: true,
                        saved_micros: 0,
                    },
                ],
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
            // The API-equivalent headline, what was paid by key, the cache savings and unpriced row.
            let headline = alpaa_engine::tally::said::period_cost(&data).unwrap();
            let detail = alpaa_engine::tally::said::period_cost_detail(&data).unwrap();
            let unpriced_word = alpaa_engine::tally::said::unpriced();
            let saved = alpaa_engine::tally::said::saved_by_cache()
                .replace("{cost}", &alpaa_engine::tally::said::cost(2_850_000));
            let on_row = alpaa_engine::tally::said::saved()
                .replace("{cost}", &alpaa_engine::tally::said::cost(2_850_000));
            a.handle(crate::port::Msg::Analytics(Box::new(data)));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} analytics"), &lines);
                assert!(has(&lines, top), "{lines:?}");
                assert!(has(&lines, "1,5 M") || has(&lines, "1.5 M"), "{lines:?}");
                // Small, the dialog keeps the ranking's row in view, its top scrolled away.
                if w == 120 {
                    assert!(has(&lines, &headline), "{lines:?}");
                    assert!(has(&lines, &detail), "{lines:?}");
                    assert!(has(&lines, unpriced_word), "{lines:?}");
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

#[test]
fn analytics_wraps_and_fits_on_narrow_terminals() {
    for l in [Lang::En, Lang::Fr] {
        in_lang(l, || {
            let mut a = app();
            let today = alpaa_engine::tally::today();
            a.overlay = Some(Overlay::Analytics(crate::app::AnalyticsDialog::default()));
            let s = share(200_000, 15_000_000, 90_000, 123_456_789);
            let data = Analytics {
                today,
                first: alpaa_engine::tally::first_shown(today),
                days: vec![DayTotal {
                    day: today,
                    share: s,
                }],
                from: today - 29,
                to: today,
                total: s,
                paid_micros: 12_340_000,
                unpriced: true,
                year_cost_detail: true,
                by_model: vec![ModelShare {
                    connector: "openai".into(),
                    model: "gpt-6.1-sol".into(),
                    share: s,
                    paid_micros: 12_340_000,
                    unpriced: false,
                    saved_micros: 28_500_000,
                }],
                turns: s,
                saved_micros: 28_500_000,
                ..Analytics::default()
            };
            let on_row = alpaa_engine::tally::said::saved()
                .replace("{cost}", &alpaa_engine::tally::said::cost(28_500_000));
            let cost = alpaa_engine::tally::said::cost(123_456_789);
            a.handle(crate::port::Msg::Analytics(Box::new(data)));
            // Narrow terminal: headline, detail, model row and cache savings stay intact without
            // overflowing the dialog width.
            let (lines, _) = draw(&mut a, 56, 30);
            show(&format!("{l:?} 56x30 narrow analytics"), &lines);
            assert!(has(&lines, &cost), "{lines:?}");
            assert!(has(&lines, &on_row), "{lines:?}");
        });
    }
}
