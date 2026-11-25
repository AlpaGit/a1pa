//! Where the context goes (item 41): the dialog of the palette, the kinds of call told and Tab
//! between them, a row a part with its bytes, the last call's tokens and the average, the
//! memory's levels and the instruction files under theirs.

use alpaa_engine::context::{
    Call, Counted, Instruction, Level, Part, Rate, Share, SkillShare, Spread,
};
use alpaa_engine::lang::Lang;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{draw, has, in_lang, show};
use crate::app::Overlay;
use crate::app::tests::app;

fn turn() -> Spread {
    let share = |part, tokens: u64| Share {
        part,
        bytes: tokens * 3,
        tokens,
    };
    let shares = vec![
        share(Part::System, 1_300),
        share(Part::Skills, 2_100),
        share(Part::Tools, 660),
        share(Part::Instructions, 8_200),
        Share {
            part: Part::Agent,
            bytes: 0,
            tokens: 14_000,
        },
        share(Part::Memory, 41_000),
        share(Part::Messages, 900),
    ];
    let level = |level, tokens: u64| Level {
        level,
        bytes: tokens * 3,
        tokens,
    };
    Spread {
        call: Call::Turn,
        average: shares.clone(),
        shares,
        levels: vec![
            level(0, 9_000),
            level(1, 4_000),
            level(2, 6_000),
            level(3, 8_000),
            level(4, 6_000),
            level(5, 8_000),
        ],
        skills: vec![SkillShare {
            name: "rust".into(),
            bytes: 6_000,
            tokens: 2_000,
            whole: true,
        }],
        instructions: vec![Instruction {
            path: "C:/work/app/AGENTS.md".into(),
            bytes: 24_600,
            tokens: 8_200,
        }],
        window: 200_000,
        counted: Some(Counted {
            first: 66_060,
            read: 61_000,
            wrote: 5_060,
            last: 70_000,
            traffic: None,
            reported_only: false,
        }),
        rate: Rate {
            centi: 300,
            learned: true,
        },
    }
}

fn compaction() -> Spread {
    let share = |part, bytes: u64| Share {
        part,
        bytes,
        tokens: bytes * 10 / 33,
    };
    let shares = vec![
        share(Part::System, 4_200),
        share(Part::Memory, 24_000),
        share(Part::Task, 690),
        share(Part::Source, 1_020),
    ];
    Spread {
        call: Call::Compaction,
        average: shares.clone(),
        shares,
        window: 200_000,
        ..Spread::default()
    }
}

#[test]
fn the_dialog_says_where_the_context_goes() {
    for (l, title, file, source) in [
        (
            Lang::Fr,
            "Où part le contexte",
            "Fichiers d'instructions",
            "À résumer",
        ),
        (
            Lang::En,
            "Where the context goes",
            "Instruction files",
            "To summarize",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.overlay = Some(Overlay::Spread(0, Call::Turn));
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 context-nothing"), &lines);
            assert!(has(&lines, title));
            let id = a.current.clone().unwrap();
            a.threads
                .entry(id.clone())
                .or_default()
                .spreads
                .keep(turn());
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} context"), &lines);
                let (memory, size) = if l == Lang::Fr {
                    ("41,0 k", "123,0 Ko")
                } else {
                    ("41.0 k", "123.0 KB")
                };
                assert!(has(&lines, file) && has(&lines, "AGENTS.md") && has(&lines, memory));
                assert!(has(&lines, "rust") && has(&lines, size));
            }
            // At 80 by 24 the rows do not all fit: scrolled down, the provider's count and the
            // rate learned show.
            a.overlay = Some(Overlay::Spread(99, Call::Turn));
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 context-end"), &lines);
            let (counted, learned) = if l == Lang::Fr {
                ("Compté par", "appris")
            } else {
                ("Counted by", "learned")
            };
            assert!(has(&lines, counted) && has(&lines, learned));
            // A compaction told too: Tab shows it, with what it summarizes.
            a.threads.entry(id).or_default().spreads.keep(compaction());
            a.overlay = Some(Overlay::Spread(0, Call::Turn));
            a.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
            assert!(matches!(
                a.overlay,
                Some(Overlay::Spread(0, Call::Compaction))
            ));
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 context-compaction"), &lines);
            assert!(has(&lines, source) && has(&lines, "Tab"));
            a.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
            assert!(matches!(a.overlay, Some(Overlay::Spread(0, Call::Turn))));
        });
    }
}

/// Opened from the palette, the dialog asks what the conversation took since it began, and says
/// it at its head: its tokens, the share read from the cache, its cost, and where they went.
#[test]
fn the_dialog_says_what_the_conversation_took() {
    use alpaa_engine::tally::{Share as Taken, Tokens, Used};
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.input(super::ctrl('k'));
        crate::app::tests::type_text(&mut a, "Où part le contexte");
        a.input(super::key(KeyCode::Enter));
        assert!(a.port.took("used a"), "{:?}", a.port.calls.borrow());
        let share = |input, cache_read, cache_write, output, micros| Taken {
            tokens: Tokens {
                input,
                cache_read,
                cache_write,
                output,
            },
            micros,
        };
        a.handle(crate::port::Msg::Used {
            id: "a".into(),
            used: Some(Used {
                total: share(51_000, 1_320_000, 73_000, 45_000, 2_030_000),
                turns: share(42_000, 1_180_000, 61_000, 38_000, 1_870_000),
                summaries: share(9_000, 140_000, 12_000, 7_000, 160_000),
                other: Taken::default(),
                subchats: Taken::default(),
                reviewers: Taken::default(),
                priced: true,
                unpriced: false,
            }),
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("Fr 80x24 context-used", &lines);
        assert!(
            has(
                &lines,
                "Consommé : 1,5 M tokens, 91 % lus depuis le cache, 2,03\u{a0}$"
            ),
            "{lines:#?}"
        );
        assert!(
            has(&lines, "Tours : 1,3 M, Résumés : 168,0 k"),
            "{lines:#?}"
        );
    });
}
