use std::sync::Arc;

use alpaa_core::Usage;
use alpaa_memory::store::record::framed_len;

use super::days::year_path;
use super::*;

/// A tally in `dir`, on the current runtime.
fn tally(dir: &Path) -> Arc<Tally> {
    Tally::load(dir, Handle::current())
}

fn usage(input: u64, read: u64, output: u64) -> Usage {
    Usage {
        input,
        cache_read: read,
        cache_write: 0,
        output,
        web_searches: 0,
        cache_write_long: 0,
    }
}

fn spent<'a>(conv: Option<&'a str>, connector: &'a str, model: &'a str, u: Usage) -> Spent<'a> {
    Spent {
        conversation: conv,
        connector,
        model,
        speed: None,
        purpose: Purpose::Turn,
        usage: u,
        micros: 0,
    }
}

fn names(_: &str) -> Option<(String, bool)> {
    None
}

struct NoPrices;

impl PriceSource for NoPrices {
    type Resolved = ();

    fn resolve(&self, _: &str, _: &str) -> Option<()> {
        None
    }

    fn price_day(&self, _: (), _: DayNo) -> alpaa_connectors::Day {
        alpaa_connectors::Day::from_days(0)
    }

    fn unit_rate(
        &self,
        _: (),
        _: Option<&str>,
        _: alpaa_connectors::Day,
    ) -> Option<alpaa_connectors::UnitRate> {
        None
    }

    fn is_paid_connector(&self, _: &str) -> bool {
        false
    }
}

/// A day's calls add up by conversation, model and purpose, and come back whole from the disk
/// after a restart; a call that reports nothing adds nothing.
#[tokio::test]
async fn a_days_calls_add_up_and_come_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let day = 20_400;
    let t = tally(dir.path());
    t.add_on(
        day,
        &spent(Some("c1"), "claude", "opus", usage(10, 1000, 50)),
    );
    t.add_on(
        day,
        &spent(Some("c1"), "claude", "opus", usage(5, 2000, 20)),
    );
    t.add_on(
        day,
        &Spent {
            purpose: Purpose::Summary,
            micros: 700,
            ..spent(Some("c2"), "key", "sonnet", usage(100, 0, 10))
        },
    );
    t.add_on(day, &spent(None, "key", "haiku", usage(0, 0, 0)));
    t.flush();

    let back = tally(dir.path());
    let a = back.analytics_on(day, day, day, names, &NoPrices);
    assert_eq!(a.total.tokens.total(), 15 + 3000 + 70 + 110);
    assert_eq!(a.total.micros, 700);
    assert_eq!(a.turns.tokens.cache_read, 3000);
    assert_eq!(a.summaries.tokens.total(), 110);
    assert_eq!(a.other, Share::default());
    let models: Vec<(&str, &str, u64)> = a
        .by_model
        .iter()
        .map(|m| {
            (
                m.connector.as_str(),
                m.model.as_str(),
                m.share.tokens.total(),
            )
        })
        .collect();
    assert_eq!(models, [("claude", "opus", 3085), ("key", "sonnet", 110)]);
    assert_eq!(a.days.len(), 1, "a call that reported nothing left no day");
}

/// A day gone by goes to its year's file once, compressed, and the next day starts on its own;
/// a crash after the append, before the day's file was replaced, never counts the day twice.
#[tokio::test]
async fn a_day_gone_by_is_sealed_once_in_its_year() {
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    let (d1, d2) = (20_400, 20_401);
    t.add_on(d1, &spent(Some("c1"), "claude", "opus", usage(1, 2, 3)));
    t.flush();
    // The crash: the day's file still holds d1, while the year's file got it already.
    let day_file = std::fs::read(dir.path().join("tally/day.bin")).unwrap();
    t.add_on(d2, &spent(Some("c1"), "claude", "opus", usage(10, 20, 30)));
    t.flush();
    std::fs::write(dir.path().join("tally/day.bin"), &day_file).unwrap();
    let back = tally(dir.path());
    back.flush();
    let a = back.analytics_on(d2, d1, d2, names, &NoPrices);
    let totals: Vec<(DayNo, u64)> = a
        .days
        .iter()
        .map(|d| (d.day, d.share.tokens.total()))
        .collect();
    assert_eq!(
        totals,
        [(d1, 6)],
        "d1 once; d2 was lost with the day's file the crash put back"
    );
    let year = std::fs::read(year_path(&dir.path().join("tally"), d1)).unwrap();
    assert!(
        year.len() < 120,
        "a small day is a small block: {} bytes",
        year.len()
    );
}

/// A torn tail is cut before the next day is appended, and a day whose bytes went bad costs that
/// day only: the days after it are found again.
#[tokio::test]
async fn a_damaged_year_loses_only_what_is_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    for d in 20_400..20_404 {
        t.add_on(
            d,
            &spent(Some("c"), "k", "m", usage(u64::from(d as u32), 0, 1)),
        );
    }
    t.flush();
    let path = year_path(&dir.path().join("tally"), 20_400);
    let mut bytes = std::fs::read(&path).unwrap();
    // The second day's block: one byte of its compressed rows flipped.
    let second = MAGIC.len() + framed_len(&bytes[MAGIC.len()..]).unwrap() + 8;
    bytes[second] ^= 0xff;
    // And a torn tail, as a crash in the middle of an append leaves.
    bytes.extend_from_slice(&[0x40, 1, 2, 3]);
    std::fs::write(&path, &bytes).unwrap();
    let back = tally(dir.path());
    back.add_on(20_405, &spent(Some("c"), "k", "m", usage(1, 0, 1)));
    back.add_on(20_406, &spent(Some("c"), "k", "m", usage(1, 0, 1)));
    back.flush();
    let days: Vec<DayNo> = back
        .analytics_on(20_406, 20_400, 20_406, names, &NoPrices)
        .days
        .iter()
        .map(|d| d.day)
        .collect();
    assert_eq!(days, [20_400, 20_402, 20_403, 20_405, 20_406]);
    // On disk too: the torn tail cut, the day sealed since right after the good blocks.
    let on_disk: Vec<DayNo> = super::codec::read(&std::fs::read(&path).unwrap())
        .days
        .iter()
        .map(|d| d.day)
        .collect();
    assert_eq!(on_disk, [20_400, 20_402, 20_403, 20_405]);
}

/// A year's file that cannot be written: its days wait in the day's file, and a restart still
/// has them.
#[tokio::test]
async fn days_a_year_refuses_wait_in_the_days_file() {
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    // A folder where the year's file goes.
    std::fs::create_dir_all(year_path(&dir.path().join("tally"), 20_400)).unwrap();
    t.add_on(20_400, &spent(Some("c"), "k", "m", usage(5, 0, 1)));
    t.add_on(20_401, &spent(Some("c"), "k", "m", usage(7, 0, 1)));
    t.flush();
    let back = tally(dir.path());
    let days: Vec<DayNo> = back
        .analytics_on(20_401, 20_400, 20_401, names, &NoPrices)
        .days
        .iter()
        .map(|d| d.day)
        .collect();
    assert_eq!(days, [20_400, 20_401]);
}

/// A key's month: the days of the month gone by and today, each faster speed's share apart;
/// another month's days and other connectors' do not count.
#[tokio::test]
async fn a_keys_month_counts_its_days_and_its_speeds() {
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    let first = month_start(month_of(20_400));
    let priced = |micros, speed| Spent {
        micros,
        speed,
        ..spent(Some("c"), "key", "opus", usage(10, 0, 10))
    };
    t.add_on(first - 1, &priced(5_000, None));
    t.add_on(first, &priced(1_000, None));
    t.add_on(first + 1, &priced(2_000, Some("fast")));
    t.add_on(
        first + 1,
        &Spent {
            connector: "other",
            ..priced(9_000, None)
        },
    );
    t.flush();
    t.read_month();
    let spend = t.month_on(first + 1, "key");
    assert_eq!(spend.micros, 3_000);
    assert_eq!(spend.speeds.get("fast"), Some(&2_000));
    assert_eq!(t.month_on(first + 1, "nobody"), Spend::default());
}

/// The conversations that took most come first, ten at most, with their titles; one in the trash
/// still counts and says so; one that is gone keeps its place, untitled.
#[tokio::test]
async fn the_ranking_puts_the_heaviest_first() {
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    let day = 20_400;
    for k in 0..12u64 {
        let id = format!("c{k}");
        t.add_on(day, &spent(Some(&id), "k", "m", usage(100 * (k + 1), 0, 0)));
    }
    let title = |id: &str| match id {
        "c11" => Some(("Plan".to_string(), false)),
        "c10" => Some(("Old".to_string(), true)),
        _ => None,
    };
    let a = t.analytics_on(day, day, day, title, &NoPrices);
    let top: Vec<(&str, &str, bool)> = a
        .top
        .iter()
        .take(3)
        .map(|c| (c.id.as_str(), c.title.as_str(), c.trashed))
        .collect();
    assert_eq!(
        top,
        [
            ("c11", "Plan", false),
            ("c10", "Old", true),
            ("c9", "", false)
        ]
    );
    assert_eq!(a.top.len(), TOP);
}

/// What the cache saved, by model and for the period: both API-key calls and valued subscription
/// calls count at the speed they ran at, days outside the period are left out, cache-write-only
/// rows still deduct their write premium from the model's savings, a model with no cache reads
/// saves nothing, and both `resolve` and `unit_rate` are cached once per unique key.
#[tokio::test]
async fn the_cache_savings_add_up_by_model_and_speed() {
    use alpaa_connectors::{Day, UnitRate};
    use std::cell::Cell;

    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    let day = 20_400;
    let priced = |conv, model, speed, u: Usage| Spent {
        speed,
        micros: 1,
        ..spent(Some(conv), "key", model, u)
    };
    // The day before first: a day is written once it is over (billed, outside period -> skipped).
    t.add_on(day - 1, &priced("a", "opus", None, usage(0, 9_000, 0)));
    t.add_on(day, &priced("a", "opus", None, usage(10, 1_000, 5)));
    t.add_on(day, &priced("b", "opus", None, usage(10, 2_000, 5)));
    t.add_on(day, &priced("a", "opus", Some("fast"), usage(0, 500, 0)));
    // Billed row with no cache tokens: skips resolve and unit_rate completely.
    t.add_on(day, &priced("a", "fresh", None, usage(90, 0, 5)));
    // Account calls on the same model: valued at API rates, cache savings included.
    t.add_on(day, &spent(Some("a"), "plan", "opus", usage(0, 7_000, 0)));
    t.add_on(day, &spent(Some("b"), "plan", "opus", usage(0, 1_000, 0)));
    // Cache-write-only first turn on another conversation: must still deduct write premium.
    let mut seed = usage(0, 0, 0);
    seed.cache_write = 1_000;
    t.add_on(day, &spent(Some("c"), "plan", "opus", seed));
    // An unpriced local model: saves nothing and stays unpriced.
    t.add_on(day, &spent(Some("a"), "local", "qwen", usage(0, 4_000, 0)));

    struct Fake {
        resolves: Cell<usize>,
        lookups: Cell<usize>,
        base: UnitRate,
        fast: UnitRate,
    }
    impl PriceSource for Fake {
        type Resolved = bool;
        fn resolve(&self, _connector: &str, model: &str) -> Option<bool> {
            self.resolves.set(self.resolves.get() + 1);
            match model {
                "opus" => Some(true),
                "fresh" => Some(false),
                _ => None,
            }
        }
        fn price_day(&self, _: bool, _: DayNo) -> Day {
            Day::from_days(0)
        }
        fn unit_rate(&self, _: bool, speed: Option<&str>, _: Day) -> Option<UnitRate> {
            self.lookups.set(self.lookups.get() + 1);
            match speed {
                Some("fast") => Some(self.fast),
                _ => Some(self.base),
            }
        }
        fn is_paid_connector(&self, connector: &str) -> bool {
            connector == "key"
        }
    }
    // Input $1.10/M, write $1.50/M (+$0.40/M premium), read $0.10/M (-$1.00/M saving); 2x fast.
    let fake = Fake {
        resolves: Cell::new(0),
        lookups: Cell::new(0),
        base: UnitRate::from_usd(1.10, 1.50, 0.10, 1.00),
        fast: UnitRate::from_usd(2.20, 3.00, 0.20, 2.00),
    };
    let a = t.analytics_on(day, day, day, names, &fake);
    // Key opus: 3000 * 1 + 500 * 2 = 4000; plan opus: 8000 * 1 - 1000 * 0.4 = 7600; fresh/qwen: 0.
    assert_eq!(a.saved_micros, 11_600);
    let by: Vec<(&str, &str, u64, bool)> = a
        .by_model
        .iter()
        .map(|m| {
            (
                m.connector.as_str(),
                m.model.as_str(),
                m.saved_micros,
                m.unpriced,
            )
        })
        .collect();
    assert_eq!(
        by,
        [
            ("plan", "opus", 7_600, false),
            ("local", "qwen", 0, true),
            ("key", "opus", 4_000, false),
            ("key", "fresh", 0, false),
        ]
    );
    // Only 3 (connector, model) pairs resolved: (key, opus), (plan, opus), (local, qwen).
    // (key, fresh) is already billed with zero cache tokens, so it never resolves.
    assert_eq!(fake.resolves.get(), 3);
    // Only 3 unit_rate lookups: (key, opus, None), (key, opus, fast), (plan, opus, None).
    assert_eq!(fake.lookups.get(), 3);
}

/// Read-time valuation prices subscription calls at public API list rates on the day of the call
/// and at its speed, keeps API-key spend exact, counts retroactively priced paid-connector rows as
/// paid, flags unpriced local models per purpose honestly, sets `year_cost_detail`, and never
/// triggers per-request long-context tiers on daily token sums.
#[tokio::test]
async fn read_time_valuation_prices_accounts_by_day_and_speed_and_keeps_keys_exact() {
    use alpaa_connectors::{Day, UnitRate, price_day, rate, resolve_model};
    use chrono::NaiveDate;
    use std::cell::Cell;

    let day_of = |y: i32, m: u32, d: u32| -> DayNo {
        let date = NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
        date.signed_duration_since(epoch).num_days() as DayNo
    };
    let nov30 = day_of(2026, 11, 30);
    let dec01 = day_of(2026, 12, 1);

    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    // Day 1 (Nov 30): billed API-key call, unbilled historical API-key call, Claude account normal
    // speed + cache, and pre-change Gemini.
    t.add_on(
        nov30,
        &Spent {
            micros: 123_456,
            ..spent(Some("c1"), "openai", "gpt-6.1-sol", usage(10_000, 0, 5_000))
        },
    );
    // Historical unbilled row on a paid API-key connector: valued retroactively and counted as paid.
    t.add_on(
        nov30,
        &spent(Some("c1"), "openai", "gpt-6-luna", usage(1_000_000, 0, 0)),
    );
    let mut u_norm = usage(1_000_000, 1_000_000, 100_000);
    u_norm.cache_write = 1_000_000;
    t.add_on(nov30, &spent(Some("c1"), "claude-acct", "opus[1m]", u_norm));
    t.add_on(
        nov30,
        &Spent {
            purpose: Purpose::Summary,
            ..spent(
                Some("c2"),
                "google-acct",
                "gemini-4-carbon",
                usage(1_000_000, 0, 0),
            )
        },
    );

    // Day 2 (Dec 1): fast Claude account, post-change Gemini ($2 to $4/M), daily Haiku > 100k
    // (must use base $0.10/M UnitRate, never the per-request LONG tier), and unpriced local model.
    t.add_on(
        dec01,
        &Spent {
            speed: Some("fast"),
            ..spent(
                Some("c2"),
                "claude-acct",
                "opus[1m]",
                usage(1_000_000, 0, 0),
            )
        },
    );
    t.add_on(
        dec01,
        &Spent {
            purpose: Purpose::Summary,
            ..spent(
                Some("c2"),
                "google-acct",
                "gemini-4-carbon",
                usage(1_000_000, 0, 0),
            )
        },
    );
    t.add_on(
        dec01,
        &Spent {
            purpose: Purpose::Other,
            ..spent(Some("c3"), "claude-acct", "haiku", usage(200_000, 0, 0))
        },
    );
    t.add_on(
        dec01,
        &spent(
            Some("c3"),
            "ollama",
            "qwen3-30b-a3b",
            usage(50_000, 0, 5_000),
        ),
    );

    struct Builtin {
        resolves: Cell<usize>,
        lookups: Cell<usize>,
    }
    impl PriceSource for Builtin {
        type Resolved = &'static str;
        fn resolve(&self, connector: &str, model: &str) -> Option<&'static str> {
            self.resolves.set(self.resolves.get() + 1);
            resolve_model(model, connector == "claude-acct")
        }
        fn price_day(&self, canon: &'static str, d: DayNo) -> Day {
            price_day(canon, Day::from_days(d))
        }
        fn unit_rate(&self, canon: &'static str, speed: Option<&str>, d: Day) -> Option<UnitRate> {
            self.lookups.set(self.lookups.get() + 1);
            rate(canon, d).map(|r| UnitRate::from_model_rate(canon, r, speed, d))
        }
        fn is_paid_connector(&self, connector: &str) -> bool {
            connector == "openai"
        }
    }
    let builtin = Builtin {
        resolves: Cell::new(0),
        lookups: Cell::new(0),
    };

    let a = t.analytics_on(dec01, nov30, dec01, names, &builtin);

    // Expected costs in micro-USD (from built-in RATES / DATED in connectors::price):
    // - openai gpt-6.1-sol: 123_456 (exact recorded, paid)
    // - openai gpt-6-luna: $0.10 = 100_000 (retroactively valued on paid connector -> paid)
    // - opus[1m] normal ($4/$5/$0.20/$20): $4 + $5 + $0.20 + $2 = $11.20 = 11_200_000
    // - opus[1m] fast (2x): 2 * $4 = $8.00 = 8_000_000
    // - gemini-4-carbon Nov 30: $2.00 = 2_000_000; Dec 1: $4.00 = 4_000_000
    // - haiku 200k input at base $0.10/M (NOT $0.50/M LONG): $0.02 = 20_000
    // - ollama qwen3-30b-a3b: 0 (unpriced, Purpose::Turn)
    let expected_total =
        123_456 + 100_000 + 11_200_000 + 8_000_000 + 2_000_000 + 4_000_000 + 20_000;
    assert_eq!(a.total.micros, expected_total);
    assert_eq!(a.paid_micros, 123_456 + 100_000);
    assert!(a.unpriced);
    assert!(a.year_cost_detail);
    assert!(a.turns_unpriced);
    assert!(!a.summaries_unpriced);
    assert!(!a.other_unpriced);
    assert_eq!(a.turns.micros, 123_456 + 100_000 + 11_200_000 + 8_000_000);
    assert_eq!(a.summaries.micros, 6_000_000);
    assert_eq!(a.other.micros, 20_000);

    // Days in the grid carry the same valued costs.
    assert_eq!(a.days.len(), 2);
    assert_eq!(
        a.days[0].share.micros,
        123_456 + 100_000 + 11_200_000 + 2_000_000
    );
    assert_eq!(a.days[1].share.micros, 8_000_000 + 4_000_000 + 20_000);

    // Per-model breakdown checks.
    let find = |c: &str, m: &str| {
        a.by_model
            .iter()
            .find(|x| x.connector == c && x.model == m)
            .unwrap()
    };
    let opus = find("claude-acct", "opus[1m]");
    assert_eq!(opus.share.micros, 19_200_000);
    assert_eq!(opus.paid_micros, 0);
    assert!(!opus.unpriced);
    let gemini = find("google-acct", "gemini-4-carbon");
    assert_eq!(gemini.share.micros, 6_000_000);
    assert_eq!(gemini.paid_micros, 0);
    assert!(!gemini.unpriced);
    let key = find("openai", "gpt-6.1-sol");
    assert_eq!(key.share.micros, 123_456);
    assert_eq!(key.paid_micros, 123_456);
    assert!(!key.unpriced);
    let retro = find("openai", "gpt-6-luna");
    assert_eq!(retro.share.micros, 100_000);
    assert_eq!(retro.paid_micros, 100_000);
    assert!(!retro.unpriced);
    let local = find("ollama", "qwen3-30b-a3b");
    assert_eq!(local.share.micros, 0);
    assert_eq!(local.paid_micros, 0);
    assert!(local.unpriced);

    // Conversations in `top` also carry the valued cost.
    let c1 = a.top.iter().find(|c| c.id == "c1").unwrap();
    assert_eq!(c1.share.micros, 123_456 + 100_000 + 11_200_000);
    let c2 = a.top.iter().find(|c| c.id == "c2").unwrap();
    assert_eq!(c2.share.micros, 8_000_000 + 6_000_000);

    // 5 resolved pairs (billed gpt-6.1-sol with no cache tokens is skipped completely):
    // openai/gpt-6-luna, claude-acct/opus[1m], google-acct/gemini-4-carbon,
    // claude-acct/haiku, ollama/qwen3-30b-a3b.
    assert_eq!(builtin.resolves.get(), 5);
    // 6 distinct (connector, model, speed, price_day) rate lookups (ollama returns None at resolve):
    // gpt-6-luna, opus[1m]/None, opus[1m]/fast, gemini/Nov30, gemini/Dec1, haiku.
    assert_eq!(builtin.lookups.get(), 6);
}

/// The grid's cells: a day each from the first Monday shown, a week each from Monday to Sunday,
/// a month each over the last twelve; each sums its days, and the period asked is kept to the
/// year shown.
#[tokio::test]
async fn days_weeks_and_months_sum_their_days() {
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    // A Wednesday.
    let today = 20_404;
    assert_eq!(weekday(today), 2);
    for d in [today - 9, today - 2, today - 1, today] {
        t.add_on(d, &spent(Some("c"), "k", "m", usage(1, 0, 0)));
    }
    let a = t.analytics_on(today, 0, DayNo::MAX, names, &NoPrices);
    assert_eq!(a.first, first_shown(today));
    assert_eq!((a.from, a.to), (a.first, today), "kept to the year shown");
    assert_eq!(weekday(a.first), 0, "the grid starts on a Monday");

    let days = cells(&a, Grouping::Days);
    assert_eq!(days.len() as DayNo, today - a.first + 1);
    assert_eq!(days.last().map(|c| c.share.tokens.total()), Some(1));

    let weeks = cells(&a, Grouping::Weeks);
    let last: Vec<u64> = weeks
        .iter()
        .rev()
        .take(2)
        .map(|c| c.share.tokens.total())
        .collect();
    assert_eq!(
        last,
        [3, 1],
        "this week: Monday to today; the week before: its Monday"
    );
    assert_eq!(
        weeks.last().map(|c| (c.from, c.to)),
        Some((today - 2, today))
    );

    let months = cells(&a, Grouping::Months);
    assert_eq!(months.len(), 12);
    assert_eq!(
        months.iter().map(|c| c.share.tokens.total()).sum::<u64>(),
        4
    );

    let bars = span(&a, today - 2, today);
    assert_eq!(
        bars.iter()
            .map(|d| d.share.tokens.total())
            .collect::<Vec<_>>(),
        [1, 1, 1]
    );
}

/// The agents' time adds up by day and part, and each conversation's share of it; both come back
/// after a restart in seconds (the day under way and a day sealed alike), and the period sums its
/// days only. Ranked by tokens, a conversation shows its own time; ranked by building and
/// testing, those that built come first, the most first, with or without tokens, and one that
/// never built is left out.
#[tokio::test]
async fn the_agents_time_adds_up_by_day_and_conversation_and_comes_back() {
    use crate::timing::{Part, Rank, Times};
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    let (d1, d2) = (20_400, 20_401);
    t.add_on(d1, &spent(Some("c1"), "claude", "opus", usage(10, 0, 5)));
    t.add_on(d1, &spent(Some("c2"), "claude", "opus", usage(90, 0, 5)));
    t.add_time_on(d1, Some("c1"), Part::Build, 60_000);
    t.add_time_on(d1, Some("c1"), Part::Build, 1_400);
    t.add_time_on(d1, Some("c2"), Part::Think, 2_000);
    // An agent that reports no usage, and a day's time that is no conversation's.
    t.add_time_on(d2, Some("c3"), Part::Build, 90_000);
    t.add_time_on(d2, Some("c3"), Part::Code, 30_000);
    t.add_time_on(d2, None, Part::Read, 4_000);
    // Under half a second: nothing of it is written.
    t.add_time_on(d2, Some("c4"), Part::Think, 300);
    t.flush();
    let back = tally(dir.path());
    let both = back.analytics_on(d2, d1, d2, names, &NoPrices);
    assert_eq!(
        both.time,
        Times([151_000, 30_000, 4_000, 0, 2_000]),
        "in seconds"
    );
    let own = |a: &Analytics, id: &str| a.top.iter().find(|c| c.id == id).map(|c| c.time);
    assert_eq!(own(&both, "c1"), Some(Times([61_000, 0, 0, 0, 0])));
    assert_eq!(own(&both, "c2"), Some(Times([0, 0, 0, 0, 2_000])));
    let second = back.analytics_on(d2, d2, d2, names, &NoPrices);
    assert_eq!(second.time, Times([90_000, 30_000, 4_000, 0, 0]));
    assert!(second.top.is_empty(), "no tokens that day");

    let built = back.analytics(d2, d1, d2, Rank::Build, names, &NoPrices);
    assert_eq!(built.rank, Rank::Build);
    let ids: Vec<&str> = built.top.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["c3", "c1"], "the most building first, c2 never built");
    assert_eq!(built.top[0].time, Times([90_000, 30_000, 0, 0, 0]));
    assert_eq!(built.top[0].share, Share::default());
    assert_eq!(built.top[1].share.tokens.total(), 15);
}

/// A day's time in its block, as versions read it: one without a time reads none; one from a
/// later version with more parts keeps the parts this one knows, and the rest is left; the
/// conversations' shares after it are read the same way, and a day written before them has none.
#[test]
fn a_days_time_reads_across_versions() {
    use alpaa_memory::store::record::{frame, put_varint};
    let block = |time: &[u64], convs: &[(u64, &[u64])]| {
        let mut raw = Vec::new();
        // One name, no row.
        put_varint(&mut raw, 1);
        put_varint(&mut raw, 2);
        raw.extend_from_slice(b"c1");
        put_varint(&mut raw, 0);
        if !time.is_empty() {
            put_varint(&mut raw, time.len() as u64);
            for t in time {
                put_varint(&mut raw, *t);
            }
        }
        if convs.is_empty() && !time.is_empty() {
            // A later version's empty list, then what it adds after it.
            put_varint(&mut raw, 0);
        }
        if let Some((_, first)) = convs.first() {
            put_varint(&mut raw, convs.len() as u64);
            put_varint(&mut raw, first.len() as u64);
            for (name, secs) in convs {
                put_varint(&mut raw, *name);
                for s in *secs {
                    put_varint(&mut raw, *s);
                }
            }
            // A later version's reviews: four counts, the fourth unknown here.
            for v in [4, 1, 2, 3, 7] {
                put_varint(&mut raw, v);
            }
        }
        let mut payload = Vec::new();
        put_varint(&mut payload, 20_400);
        payload.extend(zstd::bulk::compress(&raw, 3).unwrap());
        let mut bytes = MAGIC.to_vec();
        frame(&payload, &mut bytes);
        bytes
    };
    use crate::timing::Times;
    let read = |bytes: Vec<u8>| super::codec::read(&bytes).days.remove(0);
    assert_eq!(read(block(&[], &[])).time, Times::default());
    let older = read(block(&[1, 2, 3, 4, 5, 6], &[]));
    assert_eq!(older.time, Times([1_000, 2_000, 3_000, 4_000, 5_000]));
    assert!(older.convs.is_empty(), "written before the shares");
    // A later version's: six parts, and a share for a name the day does not list (left).
    let later = read(block(
        &[1, 2, 3, 4, 5, 6],
        &[(0, &[7, 0, 0, 0, 1, 2]), (5, &[1; 6])],
    ));
    assert_eq!(later.time, Times([1_000, 2_000, 3_000, 4_000, 5_000]));
    assert_eq!(
        later.reviews,
        Reviews {
            started: 1,
            findings: 2,
            addressed: 3
        }
    );
    let shares: Vec<(u32, Times)> = later.convs.into_iter().collect();
    assert_eq!(shares, [(0, Times([7_000, 0, 0, 0, 1_000]))]);
    assert!(older.reviews.is_empty(), "written before the reviews");
}

/// The reviews a1pa started add up by day and come back after a restart, a day of reviews alone
/// too (its time and its shares written as none); the period sums its days.
#[tokio::test]
async fn reviews_add_up_and_come_back() {
    use crate::timing::Part;
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    let (d1, d2) = (20_400, 20_401);
    let started = Reviews {
        started: 1,
        ..Reviews::default()
    };
    t.add_reviews_on(d1, started);
    t.add_reviews_on(
        d1,
        Reviews {
            findings: 3,
            ..Reviews::default()
        },
    );
    t.add_reviews_on(d2, started);
    t.add_reviews_on(
        d2,
        Reviews {
            findings: 2,
            addressed: 2,
            ..Reviews::default()
        },
    );
    t.add_time_on(d2, Some("c1"), Part::Code, 60_000);
    t.flush();
    let back = tally(dir.path());
    let both = back.analytics_on(d2, d1, d2, names, &NoPrices);
    assert_eq!(
        both.reviews,
        Reviews {
            started: 2,
            findings: 5,
            addressed: 2
        }
    );
    assert_eq!(both.time.of(Part::Code), 60_000, "the time beside them");
    let first = back.analytics_on(d2, d1, d1, names, &NoPrices);
    assert_eq!(first.reviews.findings, 3);
    assert_eq!(first.reviews.addressed, 0);
}

/// Four shades for the days that used anything, by their quartiles; nothing is the fifth.
#[test]
fn shades_follow_the_quartiles_of_the_days_used() {
    let s = steps([0, 10, 20, 30, 40].into_iter());
    assert_eq!(s, [20, 30, 40]);
    assert_eq!([0, 10, 20, 30, 40].map(|t| shade(t, &s)), [0, 1, 2, 3, 4]);
    assert_eq!(steps(std::iter::empty()), [1, 1, 1]);
}

/// A busy year stays small on disk: 300 days of work, twenty conversations a day on three
/// connectors and five models, turns, summaries and titles, and the agents' time in each part,
/// shared by the day's twenty conversations (what `docs/STORAGE.md` §8 reports).
#[tokio::test]
async fn a_busy_year_stays_small() {
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let models = [
        ("claude", "claude-opus-5-5"),
        ("claude", "claude-sonnet-5-5"),
        ("chatgpt", "gpt-6-astra"),
        ("key", "gpt-6.1-sol"),
        ("key", "gpt-6-luna"),
    ];
    let first = 20_400;
    for day in first..first + 300 {
        for c in 0..20u64 {
            let conv = format!(
                "{:016x}",
                0x01a1_0000_0000_0000u64 + (day as u64 * 7 + c) % 400
            );
            let (connector, model) = models[next(5) as usize];
            for purpose in [Purpose::Turn, Purpose::Summary] {
                let u = usage(next(40_000), next(3_000_000), next(30_000));
                let micros = if connector == "key" {
                    next(2_000_000)
                } else {
                    0
                };
                t.add_on(
                    day,
                    &Spent {
                        purpose,
                        micros,
                        ..spent(Some(&conv), connector, model, u)
                    },
                );
            }
        }
        t.add_on(
            day,
            &Spent {
                purpose: Purpose::Other,
                ..spent(None, "key", "gpt-6-luna", usage(900, 0, 30))
            },
        );
        // The agents' time that day: up to two hours in every part, in shares of the day's
        // twenty conversations (apart from the tokens' draws, so that they stay the same).
        for part in crate::timing::Part::ALL {
            for c in 0..20u64 {
                let conv = format!(
                    "{:016x}",
                    0x01a1_0000_0000_0000u64 + (day as u64 * 7 + c) % 400
                );
                let draw = (day as u64 * 7_919 + part.index() as u64 * 104_729 + c * 15_485_863)
                    * 2_654_435;
                t.add_time_on(day, Some(&conv), part, draw % 360_000);
            }
        }
        // a1pa's reviews that day: up to a dozen, their findings, most taken up (apart from the
        // other draws too).
        let draw = (day as u64 * 6_700_417) % 1_000;
        let findings = draw % 25;
        t.add_reviews_on(
            day,
            Reviews {
                started: 1 + draw % 12,
                findings,
                addressed: findings * 3 / 4,
            },
        );
    }
    t.flush();
    let year = std::fs::metadata(year_path(&dir.path().join("tally"), first))
        .unwrap()
        .len()
        + std::fs::metadata(year_path(&dir.path().join("tally"), first + 299))
            .map_or(0, |m| m.len());
    let day = std::fs::metadata(dir.path().join("tally/day.bin"))
        .unwrap()
        .len();
    println!(
        "a busy year: {year} bytes sealed ({} per day), the day under way {day} bytes",
        year / 299
    );
    assert!(year < 500_000, "{year} bytes");
}

/// A write that would change nothing leaves the day's file as it is: time that rounds to no
/// second (a chat's turns in simulated time wrote the same bytes thousands of times).
#[tokio::test]
async fn what_changes_nothing_is_not_written_again() {
    use crate::timing::Part;
    let dir = tempfile::tempdir().unwrap();
    let t = tally(dir.path());
    let d = 20_400;
    t.add_time_on(d, Some("c1"), Part::Build, 60_000);
    t.flush();
    let file = dir.path().join("tally").join("day.bin");
    let before = std::fs::read(&file).unwrap();
    // Gone from the disk: a write would bring it back.
    std::fs::remove_file(&file).unwrap();
    t.add_time_on(d, Some("c1"), Part::Build, 300);
    t.flush();
    assert!(!file.exists(), "the same bytes, not written again");
    t.add_time_on(d, Some("c1"), Part::Build, 1_000);
    t.flush();
    let after = std::fs::read(&file).unwrap();
    assert_ne!(after, before, "a second more, written");
}

/// A conversation's own calls add up over its days, across a year's end and a restart, its
/// turns and summaries apart; another conversation's are not its own unless it started it (its
/// sub-conversations and reviewers, in its total and apart), and its cost says something only
/// where a call had a price.
#[tokio::test]
async fn a_conversations_calls_add_up_over_its_days() {
    let dir = tempfile::tempdir().unwrap();
    // Two days in two years, both past.
    let (first, next) = (20_000, 20_300);
    let t = tally(dir.path());
    t.add_on(
        first,
        &spent(Some("c1"), "claude", "opus", usage(10, 90, 5)),
    );
    t.add_on(first, &spent(Some("c2"), "claude", "opus", usage(1, 1, 1)));
    t.add_on(
        next,
        &Spent {
            purpose: Purpose::Summary,
            micros: 300,
            ..spent(Some("c1"), "key", "sonnet", usage(100, 0, 10))
        },
    );
    t.flush();

    let back = tally(dir.path());
    let own = |id: &'static str| std::collections::HashMap::from([(id, Whose::Own)]);
    let c1 = back.used(&own("c1"), first, next);
    assert_eq!(c1.total.tokens.total(), 105 + 110);
    assert_eq!(c1.turns.tokens.total(), 105);
    assert_eq!(c1.summaries.micros, 300);
    assert!(c1.priced);
    // 90 read from the cache of 200 tokens of input.
    assert_eq!(c1.cached_percent(), Some(45));
    let c2 = back.used(&own("c2"), first, next);
    assert_eq!(c2.total.tokens.total(), 3);
    assert!(!c2.priced);
    assert_eq!(back.used(&own("c3"), first, next), Used::default());
    // c2 started by c1, as one of its reviewers: in c1's total, apart.
    let family = std::collections::HashMap::from([("c1", Whose::Own), ("c2", Whose::Reviewer)]);
    let both = back.used(&family, first, next);
    assert_eq!(both.total.tokens.total(), 215 + 3);
    assert_eq!((both.turns, both.reviewers.tokens.total()), (c1.turns, 3));
    assert_eq!(Used::default().cached_percent(), None);

    // As the interfaces say it: a cost only where a call had a price, the parts only past turns.
    crate::lang::set(crate::lang::Lang::En);
    let cost = |m: u64| format!("{m} micro-USD");
    assert_eq!(
        said::used(&c1, cost),
        "Used: 215 tokens, 45% read from the cache, 300 micro-USD for what has a price"
    );
    assert_eq!(said::used_parts(&c1), "Turns: 105, Summaries: 110");
    assert_eq!(
        said::used(&c2, cost),
        "Used: 3 tokens, 50% read from the cache"
    );
    assert_eq!(said::used_parts(&c2), "");
    assert_eq!(
        said::used_parts(&both),
        "Turns: 105, Summaries: 110, Reviews: 3"
    );
    assert_eq!(said::used(&Used::default(), cost), "Nothing used yet.");
}
