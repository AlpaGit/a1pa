use alpaa_core::{Block, Usage};

use super::*;

/// A compacted last request can be smaller than the first even while repeated cached prefixes
/// account for millions of tokens. Both numbers must remain visible, with the cache's volume.
#[test]
fn cached_traffic_does_not_disguise_context_after_compaction() {
    crate::lang::tests_here(Some(crate::lang::Lang::En));
    let mut spread = Spread::of(Call::Turn, 1_000_000);
    let first = Usage {
        cache_read: 520_000,
        input: 1000,
        ..Default::default()
    };
    let last = Usage {
        cache_read: 179_000,
        input: 1000,
        ..Default::default()
    };
    spread.count(&first, &last, true);
    spread.counted.as_mut().unwrap().traffic = Some(Box::new(alpaa_core::Traffic {
        requests: 20,
        first: first.prefix(),
        last: last.prefix(),
        peak: first.prefix(),
        usage: Usage {
            cache_read: 9_900_000,
            input: 100_000,
            ..Default::default()
        },
        ..Default::default()
    }));
    let line = said::under(&spread);
    assert!(line.contains("Last request's context: 180.0 k"), "{line}");
    assert!(
        line.contains("20 observed requests") && line.contains("9.9 M cache reads (99%"),
        "{line}"
    );
    assert!(line.contains("Peak context: 521.0 k"), "{line}");
}

/// A spread's bytes become tokens at its rate, each part's, level's and file's; the images'
/// fixed estimate stays as it is, and the instruction files' part is their sum.
#[test]
fn a_spread_makes_its_bytes_tokens_at_its_rate() {
    let mut s = Spread::of(Call::Turn, 200_000);
    s.add(Part::System, 3_300);
    s.add_tokens(Part::Files, 1_600);
    s.add_view(&[Block::new("0+1|aaaa\n", true)]);
    s.with_instructions(vec![
        Instruction {
            path: "AGENTS.md".into(),
            bytes: 330,
            tokens: 0,
        },
        Instruction {
            path: "CLAUDE.md".into(),
            bytes: 660,
            tokens: 0,
        },
    ]);
    s.rated(Rate::default());
    assert_eq!(s.tokens_of(Part::System), 1_000);
    assert_eq!(s.tokens_of(Part::Files), 1_600);
    assert_eq!(s.tokens_of(Part::Instructions), 300);
    assert_eq!(s.text_bytes(), 3_300 + 9 + 990);
    s.rated(Rate {
        centi: 400,
        learned: true,
    });
    assert_eq!(s.tokens_of(Part::System), 825);
    assert_eq!(s.tokens_of(Part::Instructions), 83 + 165);
}

/// What a coding agent's count holds beyond the parts weighed is its CLI's, said apart; an API's
/// count adds no part; a count below the weights adds none either.
#[test]
fn the_count_tells_what_the_cli_added() {
    let mut s = Spread::of(Call::Turn, 0);
    s.add_tokens(Part::System, 1_000);
    s.add_tokens(Part::Memory, 30_000);
    let first = Usage {
        input: 500,
        cache_read: 40_000,
        cache_write: 1_500,
        output: 0,
        web_searches: 0,
        cache_write_long: 0,
    };
    let last = Usage {
        cache_read: 50_000,
        ..first
    };
    s.count(&first, &last, true);
    assert_eq!(s.tokens_of(Part::Agent), 42_000 - 31_000);
    assert_eq!(
        s.counted,
        Some(Counted {
            first: 42_000,
            read: 40_000,
            wrote: 1_500,
            last: 52_000,
            traffic: None,
            reported_only: false,
        })
    );
    s.count(&first, &last, false);
    assert_eq!(s.tokens_of(Part::Agent), 0);
    let small = Usage {
        cache_read: 100,
        ..first
    };
    s.count(&small, &small, true);
    assert_eq!(s.tokens_of(Part::Agent), 0, "never a guess");
}

/// Each text exists in both languages, with the same placeholders.
#[test]
fn both_languages_carry_the_same_placeholders() {
    let holes = |s: &str| -> Vec<String> {
        s.split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
            .collect()
    };
    for (name, fr, en) in said::TEXTS {
        assert!(!fr.is_empty() && !en.is_empty(), "{name}");
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}
