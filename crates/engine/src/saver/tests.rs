use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_last_bytes_win_and_are_written_off_the_caller() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a").join("f.json");
    let saver = Saver::new(Handle::current());
    for k in 0..100 {
        saver.put(path.clone(), format!("{k}").into_bytes());
    }
    let start = std::time::Instant::now();
    while std::fs::read_to_string(&path).ok().as_deref() != Some("99") {
        assert!(start.elapsed() < Duration::from_secs(20), "never written");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    saver.flush();
    assert!(!saver.pending.lock().running || saver.pending.lock().files.is_empty());
}

/// Closed, what waited is on disk at once, and what comes after never is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closed_saver_writes_what_waited_then_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.json"), dir.path().join("b.json"));
    let saver = Saver::new(Handle::current());
    saver.put(a.clone(), b"a".to_vec());
    saver.close();
    assert_eq!(std::fs::read(&a).unwrap(), b"a");
    saver.put(b.clone(), b"b".to_vec());
    saver.flush();
    assert!(!b.exists());
}

/// Lines merged as a set (what either side holds); what each write came to is told.
#[derive(Default)]
struct Lines(Mutex<Vec<Vec<u8>>>);

impl Merge for Lines {
    fn merge(&self, _base: &[u8], ours: &[u8], disk: &[u8]) -> Option<Vec<u8>> {
        let mut all: Vec<&[u8]> = ours
            .split(|b| *b == b'\n')
            .chain(disk.split(|b| *b == b'\n'))
            .collect();
        all.sort();
        all.dedup();
        Some(all.join(&b'\n'))
    }

    fn written(&self, _ours: &[u8], written: &[u8]) {
        self.0.lock().push(written.to_vec());
    }
}

/// A shared write the disk already holds leaves the file as it is, and still takes in what
/// another process wrote there; a change is merged with it and written.
#[test]
fn a_shared_write_that_changes_nothing_leaves_the_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("usage.json");
    let saver = Saver::inline();
    let lines = Arc::new(Lines::default());
    let put = |bytes: &[u8]| {
        let merge: Arc<dyn Merge> = Arc::<Lines>::clone(&lines);
        saver.put_shared(path.clone(), Vec::new(), bytes.to_vec(), merge);
    };
    // A time long past on the file: a write makes a new file and moves it in place, now.
    let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let age = || {
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
    };
    let touched = || std::fs::metadata(&path).unwrap().modified().unwrap() != old;

    put(b"a");
    age();
    put(b"a");
    assert!(!touched(), "the same bytes written again");

    // Another process adds a line: the merge is what the disk holds, taken in, never written.
    std::fs::write(&path, b"a\nb").unwrap();
    age();
    put(b"a");
    assert!(
        !touched(),
        "the other process's file written again as it was"
    );
    assert_eq!(lines.0.lock().last().unwrap(), b"a\nb");

    // Another process adds a line again, and this one too: merged and written.
    std::fs::write(&path, b"a\nb\nc").unwrap();
    age();
    put(b"a\nb\nd");
    assert!(touched(), "a change never written");
    assert_eq!(std::fs::read(&path).unwrap(), b"a\nb\nc\nd");
}

/// A shared file that can't be read is never written over: what it holds may be another
/// process's, or the user's. The write fails, to be tried again; a file that could be moved in
/// place all along.
#[test]
fn a_shared_file_that_cant_be_read_is_never_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, b"the user's").unwrap();
    // A root on Unix reads it all the same: nothing to try there.
    let Some(guard) = unreadable(&path) else {
        return;
    };
    let saver = Saver::inline();
    let merge: Arc<dyn Merge> = Arc::new(Lines::default());
    saver.put_shared(path.clone(), Vec::new(), b"ours".to_vec(), merge);
    drop(guard);
    assert_eq!(std::fs::read(&path).unwrap(), b"the user's");
    // The refusal is the saver's: a move in place that reads nothing goes all the same.
    let guard = unreadable(&path);
    write_atomic(&path, b"moved").unwrap();
    drop(guard);
    assert_eq!(std::fs::read(&path).unwrap(), b"moved");
}

/// `path` refused to readers while it lives (yet moved over as ever); None where that can't be
/// had.
#[cfg(windows)]
fn unreadable(path: &Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // Shared for deletion only: a reader is refused, a move in place is not.
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x4)
        .open(path)
        .ok()
}

#[cfg(unix)]
struct Readable(std::path::PathBuf);

#[cfg(unix)]
impl Drop for Readable {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o644));
    }
}

#[cfg(unix)]
fn unreadable(path: &Path) -> Option<Readable> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
    let guard = Readable(path.to_path_buf());
    std::fs::read(path).is_err().then_some(guard)
}

#[test]
fn an_unreadable_file_is_kept_aside_under_a_free_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "broken = [").unwrap();
    keep_aside(&path);
    std::fs::write(&path, "broken again").unwrap();
    keep_aside(&path);
    let bad = |s: &str| std::fs::read_to_string(dir.path().join(s)).unwrap();
    assert_eq!(bad("config.toml.bad"), "broken = [");
    assert_eq!(bad("config.toml.bad.2"), "broken again");
}
