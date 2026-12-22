use super::*;

/// Nothing is written while nothing goes wrong; warnings fill a file that becomes the old
/// one before it passes its size, so the two hold the latest lines in that much at most.
#[test]
fn warnings_go_to_two_capped_files_and_nothing_is_written_without_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let (tx, rx) = sync_channel(ON_THE_WAY);
    drop(tx);
    write_lines(&path, 300, &rx);
    assert!(!path.exists(), "no warning, no file");

    let (tx, rx) = sync_channel(ON_THE_WAY);
    let writer = std::thread::spawn(move || write_lines(&path, 300, &rx));
    for k in 0..40 {
        tx.send(format!(
            "2026-11-09 00:00:{k:02} WARN  alpaa_engine: line {k}"
        ))
        .unwrap();
    }
    drop(tx);
    writer.join().unwrap();
    let new = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    let old = std::fs::read_to_string(dir.path().join(OLD_FILE)).unwrap();
    assert!(
        new.len() <= 300 && old.len() <= 300,
        "{} {}",
        new.len(),
        old.len()
    );
    assert!(new.ends_with("line 39\n"), "{new}");
    assert!(old.lines().count() > 3, "{old}");
}

/// A line said again and again is kept once, with its count, in the ring as in the file.
#[test]
fn a_line_repeated_is_counted_not_kept_again() {
    let mut ring = Ring::default();
    for _ in 0..3 {
        ring.push(0, "WARN  alpaa_engine: retry".into());
    }
    ring.push(0, "INFO  alpaa_engine: done".into());
    let lines = ring.lines();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].ends_with("retry (2 times more)"), "{lines:?}");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let (tx, rx) = sync_channel(ON_THE_WAY);
    for k in 0..3 {
        tx.send(format!("2026-11-09 00:00:0{k} WARN  alpaa_engine: retry"))
            .unwrap();
    }
    tx.send("2026-11-09 00:00:09 ERROR alpaa_engine: gave up".into())
        .unwrap();
    drop(tx);
    write_lines(&path, FILE_MAX, &rx);
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert_eq!(lines[1], "(the line above, 2 times more)");
}

/// A panic lands in the log file at once, from the thread that panics, with where it came
/// from; the hook set before it still runs.
#[test]
fn a_panic_is_written_to_the_log_file_at_once() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    // The test binary's own hook goes on running for the other tests' panics meanwhile.
    let original: Arc<Hook> = Arc::new(std::panic::take_hook());
    let ran = Arc::new(AtomicBool::new(false));
    let (o, r) = (Arc::clone(&original), Arc::clone(&ran));
    std::panic::set_hook(crash_hook(
        path.clone(),
        Box::new(move |info| {
            r.store(true, SeqCst);
            o(info)
        }),
    ));
    let _ = std::thread::Builder::new()
        .name("worker".into())
        .spawn(|| panic!("the disk is gone"))
        .unwrap()
        .join();
    // A message made of values may quote a conversation: left out.
    let quoted = "a private plan";
    let _ = std::thread::Builder::new()
        .name("cutter".into())
        .spawn(move || panic!("cut inside {quoted:?}"))
        .unwrap()
        .join();
    std::panic::set_hook(Box::new(move |info| original(info)));
    // Other tests' panics meanwhile land here too: each line is looked at by its thread.
    let text = std::fs::read_to_string(&path).unwrap();
    let of = |thread: &str| -> Vec<&str> {
        let mark = format!("panic in thread '{thread}'");
        text.lines().filter(|l| l.contains(&mark)).collect()
    };
    let (worker, cutter) = (of("worker"), of("cutter"));
    assert!(
        worker.len() == 1
            && worker[0].contains("ERROR panic in thread 'worker' at ")
            && worker[0].contains(file!())
            && worker[0].ends_with(": the disk is gone"),
        "{text}"
    );
    assert!(cutter.len() == 1 && !text.contains(quoted), "{text}");
    // One line per panic: every line of the file starts with its time.
    assert!(text.lines().all(|l| l.starts_with("20")), "{text}");
    assert!(ran.load(SeqCst), "the hook before it ran");
}

/// The ring keeps the latest lines in its size, and a long line is cut on a character.
#[test]
fn the_ring_keeps_the_latest_lines_in_its_size() {
    let mut ring = Ring::default();
    for k in 0..5_000 {
        ring.push(0, format!("DEBUG alpaa_engine: step {k}"));
    }
    assert!(ring.bytes <= RING_MAX);
    assert!(ring.lines().last().unwrap().ends_with("step 4999"));
    let mut long = "é".repeat(LINE_MAX);
    cut(&mut long, LINE_MAX - 1);
    assert!(long.len() < LINE_MAX && long.chars().all(|c| c == 'é'));
}

/// The UI framework's double update keeps its message, which names the entity's type, the one
/// clue to which view a crash came from; any other message made of values stays out.
#[test]
fn a_double_update_names_its_type_and_nothing_else_is_kept() {
    let gpui = r"C:\Users\u\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\gpui-0.2.2\src\app\entity_map.rs";
    let lease = "cannot read a1pa::workspace::Workspace while it is already being updated";
    assert!(names_a_type_only(gpui, lease));
    assert!(names_a_type_only(
        gpui,
        "cannot update gpui::Entity<a1pa::model::Model> while it is already being updated"
    ));
    // The same words elsewhere, or a message that could quote what the user wrote: left out.
    assert!(!names_a_type_only("crates/app/src/thread/mod.rs", lease));
    assert!(!names_a_type_only(
        gpui,
        "cannot read my \"secret plan\" while it is already being updated"
    ));
    assert!(!names_a_type_only(
        gpui,
        "cannot read my secret plan while it is already being updated"
    ));
    assert!(!names_a_type_only(
        gpui,
        "detected over-release of a entity"
    ));
}
