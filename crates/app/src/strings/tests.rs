//! The texts in both languages, numbers as each reads them, and no banned character.

use alpaa_engine::lang::Lang;

use super::*;

/// The language is one for the whole process: a test that reads a text in a language takes
/// its turn (`let _lang = in_lang(Lang::Fr);`), and English comes back when it is done.
pub(crate) fn in_lang(lang: Lang) -> LangTurn {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    alpaa_engine::lang::set(lang);
    LangTurn(turn)
}

pub(crate) struct LangTurn(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Drop for LangTurn {
    fn drop(&mut self) {
        alpaa_engine::lang::set(Lang::En);
    }
}

#[test]
fn numbers_read_in_each_language() {
    let fr = Lang::Fr;
    assert_eq!(decimal_in(fr, 0.5, 1), "0,5");
    assert_eq!(bytes_in(fr, 512), "512 o");
    assert_eq!(bytes_in(fr, 1_500), "1,5 Ko");
    assert_eq!(dollars_in(fr, 1_230_000), "1,23\u{a0}$");
    assert_eq!(tokens_in(fr, 840), "840");
    assert_eq!(tokens_in(fr, 12_500), "12,5 k");
    assert_eq!(tokens_in(fr, 3_100_000), "3,1 M");
    assert_eq!(duration_in(fr, 30_000), "1 min");
    assert_eq!(duration_in(fr, 60 * 60_000), "1 h");
    assert_eq!(duration_in(fr, 61 * 60_000), "1 h 01");
    assert_eq!(duration_in(fr, 130 * 60_000), "2 h 10");
    assert_eq!(duration_in(fr, 23 * 3_600_000 + 60_000), "23 h 01");
    assert_eq!(duration_in(fr, 3 * 86_400_000), "3 j");
    assert_eq!(duration_in(fr, 3 * 86_400_000 + 6 * 3_600_000), "3 j 6 h");
    assert_eq!(count_in(fr, 188_233), "188\u{a0}233");
    assert_eq!(count_in(fr, 999), "999");
    let en = Lang::En;
    assert_eq!(count_in(en, 1_000_000), "1,000,000");
    assert_eq!(decimal_in(en, 0.5, 1), "0.5");
    assert_eq!(bytes_in(en, 1_500), "1.5 KB");
    assert_eq!(dollars_in(en, 1_230_000), "$1.23");
    assert_eq!(tokens_in(en, 12_500), "12.5 k");
    assert_eq!(duration_in(en, 130 * 60_000), "2 h 10 min");
    assert_eq!(duration_in(en, 3 * 86_400_000 + 6 * 3_600_000), "3 d 6 h");
    assert_eq!(
        clean("Invalid API key \u{b7} Please run /login"),
        "Invalid API key. Please run /login"
    );
}

#[test]
fn windows_read_in_each_language() {
    assert_eq!(window_label_in(Lang::Fr, "five_hour"), "5 h");
    assert_eq!(window_label_in(Lang::Fr, "seven_day"), "7 jours");
    assert_eq!(window_label_in(Lang::En, "seven_day"), "7 days");
    assert_eq!(window_label_in(Lang::Fr, "300_minutes"), "5 h");
    assert_eq!(
        window_label_in(Lang::En, "some_new_window"),
        "some new window"
    );
    assert_eq!(plan_label("max"), "Max");
    assert_eq!(plan_label(""), "");
}

/// Each text exists in both languages, with the same placeholders: a sentence filled in one
/// language is filled in the other.
#[test]
fn both_languages_carry_the_same_placeholders() {
    let holes = |s: &str| {
        let mut v: Vec<String> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
            .collect();
        v.sort();
        v
    };
    for (name, fr, en) in texts::ALL
        .iter()
        .chain(agent::ALL)
        .chain(dictation::ALL)
        .chain(phone::ALL)
        .chain(smart::ALL)
        .chain(servers::ALL)
        .chain(welcome::ALL)
        .chain(git::ALL)
        .chain(models::ALL)
        .chain(prefs::ALL)
        .chain(acp::ALL)
        .chain(files::ALL)
        .chain(settings_page::ALL)
        .chain(alpaa_engine::sections::said::WORDS)
        .chain(alpaa_engine::browser::said::WORDS)
    {
        assert!(
            !fr.trim().is_empty() && !en.trim().is_empty(),
            "{name} is empty"
        );
        assert_eq!(holes(fr), holes(en), "{name}: placeholders differ");
    }
}

/// A label that shows a time left is drawn again exactly when its text changes: one moment
/// earlier it read the same, at that moment it does not.
#[test]
fn a_time_left_changes_its_text_when_said() {
    for l in [Lang::Fr, Lang::En] {
        for ms in [
            1,
            30_000,
            60_000,
            60_001,
            12 * 60_000 + 5_000,
            61 * 60_000,
            23 * 3_600_000 + 60_000,
            3 * 86_400_000 + 6 * 3_600_000 + 17 * 60_000,
        ] {
            let at = changes_in(l, ms).expect("a change ahead");
            assert!(at > 0 && at <= ms, "{ms}: {at}");
            assert_eq!(duration_in(l, ms - at + 1), duration_in(l, ms), "{ms}");
            assert_ne!(duration_in(l, ms - at), duration_in(l, ms), "{ms}");
        }
        assert_eq!(changes_in(l, 0), None);
        assert_eq!(changes_in(l, -5), None);
    }
    // "1 min" stays until the time is up; "3 j 6 h" for most of an hour, not a minute.
    assert_eq!(changes_in(Lang::Fr, 30_000), Some(30_000));
    assert!(changes_in(Lang::Fr, 3 * 86_400_000 + 6 * 3_600_000 + 17 * 60_000) > Some(60_000));
}

/// The cleanup report reads in a line: nothing done, done, and what failed with its words.
#[test]
fn the_cleanup_report_reads_in_a_line() {
    let _lang = in_lang(Lang::En);
    let mut r = alpaa_engine::cleanup::CleanupReport::default();
    assert_eq!(cleanup_line(&r), "Cleanup: nothing to do since the start");
    r.add(
        "a",
        1,
        alpaa_memory::Maintenance {
            sealed: 3,
            written: 1000,
            freed: 1_500_000,
            failed: vec!["disk full".into()],
            kept_sealed: 2_400_000,
            kept_raw: 31_500,
            ..Default::default()
        },
    );
    r.index_bytes = 412_300;
    r.index_freed = 12_500;
    assert_eq!(
        cleanup_line(&r),
        "Cleanup: 3 segments recompressed, 1.5 MB freed, 1 left as they were (disk full); \
         kept: 2.4 MB compressed, 31.5 KB being written; search index: 412.3 KB (12.5 KB given back)"
    );
}
