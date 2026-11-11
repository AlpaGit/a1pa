//! A log's writes, reads and repairs.

use super::*;
fn payload(k: u8) -> Vec<u8> {
    let mut p = vec![super::super::record::TAG_NODE, 0, k];
    p.extend(std::iter::repeat_n(b'x', 40 + k as usize));
    p
}

#[test]
fn a_failed_write_is_undone_and_the_log_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, _) = Stream::open(dir.path()).unwrap();
    let offs = s.append(&[payload(1), payload(2), payload(3)]).unwrap();
    let end = s.end();
    s.fail_after = Some(5);
    assert!(s.append(&[payload(4)]).is_err());
    assert_eq!(s.end(), end, "the end did not move");
    let after = s.append(&[payload(5)]).unwrap();
    assert_eq!(
        after,
        vec![end],
        "the next record goes where the failed one would have"
    );
    drop(s);
    let (s, repairs) = Stream::open(dir.path()).unwrap();
    assert_eq!(repairs, Repairs::default(), "nothing to repair");
    for (off, k) in offs.iter().zip([1, 2, 3]) {
        assert_eq!(s.read(*off).unwrap(), payload(k));
    }
    assert_eq!(s.read(end).unwrap(), payload(5));
}

#[test]
fn segments_are_opened_lazily_and_fds_at_most() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, _) = Stream::open(dir.path()).unwrap();
    let mut offs = Vec::new();
    for k in 0..20u8 {
        offs.extend(s.append(&[payload(k)]).unwrap());
        s.roll_if_at_least(1).unwrap();
    }
    drop(s);
    let (s, _) = Stream::open(dir.path()).unwrap();
    assert_eq!(s.open_files(), 1, "only the active segment is open");
    for (off, k) in offs.iter().zip(0..20u8) {
        assert_eq!(s.read(*off).unwrap(), payload(k));
        assert!(s.open_files() <= FDS + 1);
    }
}
