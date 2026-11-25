use std::fs;
use std::path::Path;

use super::*;

#[test]
fn yesterday_counts_nothing_today() {
    let u = ConnectorUsage {
        day: "2026-11-07".into(),
        today_micros: 5_000_000,
        today_compaction_micros: 1_000,
        total_micros: 9_000_000,
        ..Default::default()
    };
    let now = u.as_of("2026-11-08");
    assert_eq!((now.today_micros, now.today_compaction_micros), (0, 0));
    assert_eq!(now.total_micros, 9_000_000);
    assert_eq!(u.as_of("2026-11-07"), u);
}

#[test]
fn a_limit_resets_with_its_full_windows() {
    let w = |used: f32, resets_at: Option<i64>| Window {
        used,
        resets_at,
        seen_at: 0,
    };
    // The 5-hour window is used up; the week is nearly full but still takes calls: the
    // account is back when the 5 hours reset, not in five days.
    let mut u = ConnectorUsage::default();
    u.windows.insert("five_hour".into(), w(1.0, Some(5_000)));
    u.windows.insert("weekly".into(), w(0.92, Some(9_000)));
    u.windows.insert("minute".into(), w(0.1, Some(20_000)));
    assert_eq!(u.limit_resets_at(None, 1_000), Some(5_000));
    // Past that reset, if the week is what refuses now, its own reset.
    u.windows.insert("weekly".into(), w(1.0, Some(9_000)));
    assert_eq!(u.limit_resets_at(None, 5_000), Some(9_000));
    assert_eq!(u.limit_resets_at(None, 9_000), None);
    // Nothing used up (windows read a while before the refusal): the first nearly full.
    let mut u = ConnectorUsage::default();
    u.windows.insert("five_hour".into(), w(0.93, Some(7_000)));
    u.windows.insert("weekly".into(), w(0.95, Some(9_000)));
    assert_eq!(u.limit_resets_at(None, 1_000), Some(7_000));
    assert_eq!(u.seen_at(), Some(0));
}

fn w(used: f32, resets_at: Option<i64>) -> Window {
    Window {
        used,
        resets_at,
        seen_at: 0,
    }
}

#[test]
fn a_window_binds_its_account_or_one_model() {
    assert_eq!(scope("five_hour"), None);
    assert_eq!(scope("seven_day"), None);
    assert_eq!(scope("overage"), None);
    assert_eq!(scope("300_minutes"), None);
    assert_eq!(scope(LIMIT), None);
    assert_eq!(scope("seven_day_opus"), Some("opus"));
    assert_eq!(scope("seven_day_sonnet"), Some("sonnet"));
    assert_eq!(scope("limit:gpt-6.1-sol"), Some("gpt-6.1-sol"));
    // Claude Code's allowance of the call's model: kept as that model's, never the account's.
    let per_model = of_call("seven_day_overage_included", "opus");
    assert_eq!(per_model, "seven_day_overage_included:opus");
    assert_eq!(scope(&per_model), Some("opus"));
    assert_eq!(of_call("five_hour", "opus"), "five_hour");
    let bare = scope("seven_day_overage_included");
    assert!(bare.is_some_and(|k| !connect::binds(k, "opus") && !connect::binds(k, "sonnet")));
    assert!(stand_in("limit") && stand_in("limit:opus"));
    assert!(!stand_in("limits") && !stand_in("five_hour"));
    // A model's limit waits on that model's windows only.
    let mut u = ConnectorUsage::default();
    u.windows.insert("five_hour".into(), w(0.4, Some(9_000)));
    u.windows
        .insert("seven_day_opus".into(), w(1.0, Some(7_000)));
    assert_eq!(u.limit_resets_at(None, 1_000), None);
    assert_eq!(u.limit_resets_at(Some("opus"), 1_000), Some(7_000));
    assert_eq!(
        u.spent(Some("opus"), 1_000),
        vec!["seven_day_opus".to_string()]
    );
}

#[test]
fn the_gauge_shows_the_accounts_windows_and_the_first_of_two_used_up() {
    let mut u = ConnectorUsage::default();
    u.windows.insert("five_hour".into(), w(0.4, Some(9_000)));
    u.windows
        .insert("seven_day_opus".into(), w(1.0, Some(7_000)));
    u.windows
        .insert("limit:gpt-6.1-sol".into(), w(1.0, Some(8_000)));
    let top = u.top_window(1_000).map(|(n, _)| n);
    assert_eq!(
        top,
        Some("five_hour"),
        "a model's window is not the account's"
    );
    assert_eq!(
        u.top_window_for("opus", 1_000).map(|(n, _)| n),
        Some("seven_day_opus")
    );
    assert_eq!(
        u.top_window_for("sonnet", 1_000).map(|(n, _)| n),
        Some("five_hour")
    );
    // Two used up: the one that resets first, which is when the account is back, whatever
    // their names or how each rounds a full window.
    u.windows.insert("five_hour".into(), w(0.996, Some(5_000)));
    u.windows.insert(LIMIT.into(), w(1.0, Some(6_000)));
    assert_eq!(u.top_window(1_000).map(|(n, _)| n), Some("five_hour"));
    assert_eq!(u.limit_resets_at(None, 1_000), Some(5_000));
}

/// A Google account's plan meters its Gemini models and its Claude and GPT models apart: the
/// gauge shows the fuller group's window, and a Gemini model's limit waits on the Gemini week,
/// never on the other group's.
#[test]
fn a_google_accounts_groups_hold_their_own_models() {
    let mut u = ConnectorUsage::default();
    u.windows
        .insert("five_hour_gemini".into(), w(0.3, Some(4_000)));
    u.windows
        .insert("seven_day_gemini".into(), w(1.0, Some(9_000)));
    u.windows.insert("seven_day_3p".into(), w(1.0, Some(5_000)));
    u.windows.insert("five_hour_3p".into(), w(0.0, None));
    let top_for = |model: &str| u.top_window_for(model, 1_000).map(|(n, _)| n);
    assert_eq!(top_for("gemini-4-neon"), Some("seven_day_gemini"));
    assert_eq!(top_for("claude-opus-5-5"), Some("seven_day_3p"));
    // Of the two used up, the one that resets first: the account's gauge.
    assert_eq!(u.top_window(1_000).map(|(n, _)| n), Some("seven_day_3p"));
    assert_eq!(u.limit_resets_at(Some("gemini-4-neon"), 1_000), Some(9_000));
    assert_eq!(
        u.limit_resets_at(Some("gpt-oss-120b-medium"), 1_000),
        Some(5_000)
    );
}

/// A Google account's group week read says more than a limit's message said of one of its
/// models: that stand-in says nothing more, another group's model's stays.
#[test]
fn a_group_window_read_voids_its_models_stand_ins() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = UsageBook::load(&dir.path().join("usage.json"));
    let now = chrono::Utc::now().timestamp_millis();
    book.window("g", "limit:gemini-4-neon", 1.0, Some(3_600));
    book.window("g", "limit:claude-opus-5-5", 1.0, Some(3_600));
    book.window_read("g", "seven_day_gemini", 0.4, Some(7_200));
    let u = book.get("g").unwrap();
    assert!(u.spent_reset(Some("gemini-4-neon"), now).is_none());
    assert!(u.spent_reset(Some("claude-opus-5-5"), now).is_some());
}

#[test]
fn a_stand_in_gives_way_to_a_window_read_and_to_its_reset() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = UsageBook::load(&dir.path().join("usage.json"));
    let now = || chrono::Utc::now().timestamp_millis();
    let live = |book: &UsageBook, name: &str| {
        book.get("c")
            .and_then(|u| u.windows.get(name))
            .is_some_and(|w| w.used > 0.0 && w.resets_at.is_none_or(|r| r > now()))
    };
    book.window("c", LIMIT, 1.0, Some(3_600));
    book.window("c", "limit:opus", 1.0, Some(3_600));
    // Told by a call with the refusal (maybe the last read, from before it): kept.
    book.window("c", "five_hour", 0.3, Some(7_200));
    assert!(live(&book, LIMIT));
    let told = book.get("c").unwrap().seen_at();
    // Read from the account after it: the account's stand-in says nothing more, the
    // model's still does; the gauge and the waits go by the window read.
    book.window_read("c", "five_hour", 1.0, Some(7_200));
    assert!(!live(&book, LIMIT) && live(&book, "limit:opus"));
    let u = book.get("c").unwrap();
    assert_eq!(u.top_window(now()).map(|(n, _)| n), Some("five_hour"));
    assert!(u.limit_resets_at(None, now()).unwrap() - now() > 7_000_000);
    // Its word is newer than any copy of the file (a merge keeps it), but it is not the
    // provider's: what was told lately does not count it.
    assert!(u.windows[LIMIT].seen_at >= told.unwrap());
    assert_eq!(u.seen_at(), Some(u.windows["five_hour"].seen_at));
    // Its reset passed: it says nothing either.
    book.window("c", "limit:opus", 1.0, Some(0));
    std::thread::sleep(std::time::Duration::from_millis(2));
    assert!(!live(&book, "limit:opus"));
    assert_eq!(
        book.get("c").unwrap().limit_resets_at(Some("opus"), now()),
        None
    );
    // Lifted: nothing more, whatever its reset; a second time changes nothing.
    book.window("c", "limit:opus", 1.0, Some(3_600));
    assert!(book.drop_stand_ins("c", |key| key == Some("opus")));
    assert!(!live(&book, "limit:opus"));
    assert!(!book.drop_stand_ins("c", |key| key == Some("opus")));
    // Kept for one model: the account's gauge never shows it.
    let w = Window {
        used: 1.0,
        resets_at: Some(now() + 3_600_000),
        seen_at: now(),
    };
    book.put("c", "limit:gpt-6.1-sol", w);
    assert!(live(&book, "limit:gpt-6.1-sol"));
    assert_eq!(
        book.get("c").unwrap().top_window(now()).map(|(n, _)| n),
        Some("five_hour")
    );
}

#[test]
fn an_unreadable_book_is_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("usage.json");
    fs::write(&path, "{not json").unwrap();
    let book = UsageBook::load(&path);
    assert!(book.by.is_empty());
    assert_eq!(
        fs::read_to_string(dir.path().join("usage.json.bad")).unwrap(),
        "{not json"
    );
}

/// A write of the usage, merged as the engine writes it (`UsageWrite`).
fn save(saver: &Arc<crate::saver::Saver>, book: &UsageBook) {
    let merge: Arc<dyn crate::saver::Merge> = Arc::new(crate::sync::UsageWrite {
        inner: std::sync::Weak::new(),
    });
    let bytes = book.to_bytes().unwrap();
    saver.put_shared(book.path().to_path_buf(), Vec::new(), bytes, merge);
}

/// The input tokens of connector `k` in a usage file as `path` holds it.
fn input_on_disk(path: &Path) -> u64 {
    let by: BTreeMap<String, ConnectorUsage> =
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    by["k"].total.input
}

fn with_input(input: u64) -> BTreeMap<String, ConnectorUsage> {
    let u = ConnectorUsage {
        total: Usage {
            input,
            ..Usage::default()
        },
        ..ConnectorUsage::default()
    };
    [("k".to_string(), u)].into()
}

/// The usage read at the start is what the saver knows of it: what another process counts
/// after that read is added to, counted once.
#[test]
fn usage_counted_elsewhere_after_the_read_at_start_counts_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("usage.json");
    fs::write(&path, serde_json::to_vec(&with_input(10)).unwrap()).unwrap();
    let saver = crate::saver::Saver::inline();
    let mut book = UsageBook::load_known(&path, &saver);
    // Another process counts 5; this one, 3.
    fs::write(&path, serde_json::to_vec(&with_input(15)).unwrap()).unwrap();
    book.by.get_mut("k").unwrap().total.input += 3;
    save(&saver, &book);
    assert_eq!(input_on_disk(&path), 18);
}

/// A usage file that could not be read at the start leaves the book empty, knowing nothing of
/// the file: its first write adds this process's count to what the file holds once it reads.
#[test]
fn usage_not_read_at_the_start_is_never_written_over_with_an_empty_book() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("usage.json");
    // A read that fails, and not for the file's absence.
    fs::create_dir(&path).unwrap();
    let saver = crate::saver::Saver::inline();
    let mut book = UsageBook::load_known(&path, &saver);
    assert!(book.by.is_empty());
    fs::remove_dir(&path).unwrap();
    fs::write(&path, serde_json::to_vec(&with_input(10)).unwrap()).unwrap();
    book.by = with_input(3);
    save(&saver, &book);
    assert_eq!(input_on_disk(&path), 13);
}

/// Another account signed in behind a connector: its windows start again, and its card says
/// who it was and who it is now for a while, across a restart, then says nothing more.
#[test]
fn an_identity_changed_behind_an_account_is_said_for_a_while() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = UsageBook::load(&dir.path().join("usage.json"));
    let now = crate::limits::now_ms();
    let signed_in = |who: &str| alpaa_connectors::Offer {
        identity: Some(who.into()),
        ..Default::default()
    };
    assert!(!book.offer("c", signed_in("perso@exemple.fr")));
    book.window_read("c", "five_hour", 0.4, Some(3_600));
    // The same address told in other letters is the same account, as for two connectors.
    assert!(!book.offer("c", signed_in("Perso@Exemple.fr")));
    let u = book.get("c").unwrap();
    assert_eq!((u.windows.len(), u.changed(now)), (1, None));

    assert!(book.offer("c", signed_in("travail@exemple.fr")));
    // The same identity read again says it still.
    assert!(!book.offer("c", signed_in("travail@exemple.fr")));
    let u = book.get("c").unwrap();
    assert!(u.windows.is_empty());
    assert_eq!(
        u.changed(now),
        Some(("perso@exemple.fr", "travail@exemple.fr"))
    );
    let restarted: BTreeMap<String, ConnectorUsage> =
        serde_json::from_slice(&book.to_bytes().unwrap()).unwrap();
    assert_eq!(restarted["c"].changed(now), u.changed(now));
    assert_eq!(u.changed(now + CHANGE_SHOWN + 60_000), None);
}
