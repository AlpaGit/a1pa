use super::*;

fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}

fn esc() -> Event {
    key(KeyCode::Esc, KeyModifiers::NONE)
}

fn chars(s: &str) -> Vec<Event> {
    s.chars()
        .map(|c| key(KeyCode::Char(c), KeyModifiers::NONE))
        .collect()
}

/// Asked a moment ago, as the terminal is at start; `alt_bracket` as on Unix (true) or
/// Windows (false).
fn asked(alt_bracket: bool) -> (Replies, Instant) {
    let mut r = Replies::with_alt_bracket(alt_bracket);
    let now = Instant::now();
    r.asked(now);
    (r, now)
}

fn feed_all(r: &mut Replies, now: Instant, evs: Vec<Event>) -> Vec<Event> {
    evs.into_iter().flat_map(|e| r.feed(e, now)).collect()
}

/// As Windows types an answer: an Escape, then each character.
#[test]
fn an_answer_typed_as_keys_is_taken_out() {
    for alt_bracket in [false, true] {
        let (mut r, now) = asked(alt_bracket);
        let mut evs = vec![esc()];
        evs.extend(chars("]11;rgb:0c0c/0c0c/0c0c"));
        evs.push(key(KeyCode::Char('\u{7}'), KeyModifiers::NONE));
        // The attributes, then what the user types.
        evs.push(esc());
        evs.extend(chars("[?61;6;7c"));
        evs.extend(chars("h"));
        assert_eq!(feed_all(&mut r, now, evs), chars("h"));
        assert_eq!(r.text, "\x1b]11;rgb:0c0c/0c0c/0c0c\x07");
        assert!(r.attributes);
        assert!(r.idle());
    }
}

/// The console types an answer with the keys of the user's layout: in French, `]` with AltGr
/// (Ctrl+Alt), BEL as Ctrl+G.
#[test]
fn an_answer_typed_with_altgr_is_taken_out() {
    let (mut r, now) = asked(false);
    let mut evs = vec![esc()];
    evs.push(key(
        KeyCode::Char(']'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    ));
    evs.extend(chars("10;rgb:cccc/cccc/cccc"));
    evs.push(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
    assert!(feed_all(&mut r, now, evs).is_empty());
    assert_eq!(r.text, "\x1b]10;rgb:cccc/cccc/cccc\x07");
}

/// As other terminals' keys arrive: Alt+], the characters, Ctrl+G (or Alt+\ for `ESC \`).
#[test]
fn an_answer_after_alt_bracket_is_taken_out() {
    let (mut r, now) = asked(true);
    let mut evs = vec![key(KeyCode::Char(']'), KeyModifiers::ALT)];
    evs.extend(chars("10;rgb:cccc/cccc/cccc"));
    evs.push(key(KeyCode::Char('\\'), KeyModifiers::ALT));
    evs.push(key(KeyCode::Char(']'), KeyModifiers::ALT));
    evs.extend(chars("11;rgb:0c0c/0c0c/0c0c"));
    evs.push(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
    assert!(feed_all(&mut r, now, evs).is_empty());
    assert_eq!(
        r.colors(),
        Some((Rgb(0x0c, 0x0c, 0x0c), Rgb(0xcc, 0xcc, 0xcc)))
    );
    // Told once.
    assert_eq!(r.colors(), None);
}

/// AltGr+`]` (Ctrl+Alt on Windows, how French and German layouts type it) is the user's, as
/// is all that follows: nothing is eaten, Enter included.
#[test]
fn altgr_bracket_is_typed() {
    for alt_bracket in [false, true] {
        let (mut r, now) = asked(alt_bracket);
        let mut evs = chars("voir [doc");
        evs.push(key(
            KeyCode::Char(']'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ));
        evs.extend(chars(": ok"));
        evs.push(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(feed_all(&mut r, now, evs.clone()), evs);
    }
    // On Windows a plain Alt+`]` is the user's too: answers never start so there.
    let (mut r, now) = asked(false);
    let mut evs = vec![key(KeyCode::Char(']'), KeyModifiers::ALT)];
    evs.extend(chars("x"));
    assert_eq!(feed_all(&mut r, now, evs.clone()), evs);
}

/// Long after the question nothing is looked for: the deadline is checked before the key is
/// read, and a terminal never asked is never filtered.
#[test]
fn nothing_is_looked_for_after_the_question() {
    let (mut r, at) = asked(true);
    let late = at + LATE + Duration::from_millis(1);
    let mut evs = vec![esc()];
    evs.extend(chars("]11;x"));
    evs.push(key(KeyCode::Char(']'), KeyModifiers::ALT));
    evs.extend(chars("y"));
    assert_eq!(feed_all(&mut r, late, evs.clone()), evs);
    let mut never = Replies::with_alt_bracket(true);
    assert_eq!(feed_all(&mut never, at, evs.clone()), evs);
}

/// The user's own Escape, alone or before a letter, goes through.
#[test]
fn the_users_escape_goes_through() {
    let (mut r, now) = asked(false);
    assert!(r.feed(esc(), now).is_empty());
    assert!(r.holds_escape());
    assert_eq!(r.flush(), vec![esc()]);
    let out = feed_all(&mut r, now, vec![esc(), chars("x").remove(0)]);
    assert_eq!(out, vec![esc(), chars("x").remove(0)]);
}

/// What looked like the start of an answer and was not goes back as typed, the key that said
/// so after it: Enter and Backspace are never eaten.
#[test]
fn what_was_no_answer_goes_back_as_typed() {
    let (mut r, now) = asked(false);
    let mut evs = vec![esc()];
    evs.extend(chars("[12"));
    evs.push(key(KeyCode::Enter, KeyModifiers::NONE));
    evs.push(key(KeyCode::Backspace, KeyModifiers::NONE));
    evs.extend(chars("3 ok"));
    assert_eq!(feed_all(&mut r, now, evs.clone()), evs);

    let mut evs = vec![esc()];
    evs.extend(chars("]11;é"));
    evs.push(key(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(feed_all(&mut r, now, evs.clone()), evs);
}

/// A paste, or the mouse, after an Escape held goes after that Escape.
#[test]
fn a_paste_after_an_escape_comes_after_it() {
    let (mut r, now) = asked(false);
    let mut out = r.feed(esc(), now);
    out.extend(r.feed(Event::Paste("hi".into()), now));
    out.extend(r.flush());
    assert_eq!(out, vec![esc(), Event::Paste("hi".into())]);
}

/// The length bound is each answer's own: answers read before do not count.
#[test]
fn each_answer_has_its_own_length() {
    let (mut r, now) = asked(true);
    r.text = "x".repeat(600);
    let mut evs = vec![key(KeyCode::Char(']'), KeyModifiers::ALT)];
    evs.extend(chars("11;rgb:0c0c/0c0c/0c0c"));
    evs.push(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
    assert!(feed_all(&mut r, now, evs).is_empty());

    // An "answer" past the bound was none: all of it goes back, in order.
    let mut evs = vec![esc()];
    evs.extend(chars("]"));
    evs.extend(chars(&"a".repeat(LONGEST + 8)));
    assert_eq!(feed_all(&mut r, now, evs.clone()), evs);
}

/// An answer read in two parts (the start before the keys' thread, the rest on it) is still
/// taken out: the same filter reads on, wherever it was cut.
#[test]
fn an_answer_cut_in_two_is_taken_out() {
    for cut in [1, 8] {
        let (mut r, now) = asked(false);
        let mut evs = vec![esc()];
        evs.extend(chars("]11;rgb:0c0c/0c0c/0c0c"));
        evs.push(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        let rest = evs.split_off(cut);
        assert!(feed_all(&mut r, now, evs).is_empty());
        let later = now + Duration::from_millis(200);
        assert!(feed_all(&mut r, later, rest).is_empty());
        assert!(r.idle());
    }
}

/// Answers that end with `ESC \`, typed as keys, one after the other.
#[test]
fn answers_ended_by_escape_backslash() {
    let (mut r, now) = asked(false);
    let mut evs = vec![esc()];
    evs.extend(chars("]10;rgb:cccc/cccc/cccc"));
    evs.push(esc());
    evs.extend(chars("]11;rgb:0c0c/0c0c/0c0c"));
    evs.push(esc());
    evs.extend(chars("\\"));
    assert!(feed_all(&mut r, now, evs).is_empty());
    assert!(r.answered());
    assert_eq!(
        r.colors(),
        Some((Rgb(0x0c, 0x0c, 0x0c), Rgb(0xcc, 0xcc, 0xcc)))
    );
}

/// Asked again (the terminal back in focus): the colors are told again.
#[test]
fn asked_again_tells_again() {
    let (mut r, now) = asked(false);
    let answer = |hex: &str| {
        let mut evs = vec![esc()];
        evs.extend(chars(&format!("]10;rgb:{hex}/{hex}/{hex}")));
        evs.push(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        evs.push(esc());
        evs.extend(chars("]11;rgb:0000/0000/0000"));
        evs.push(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        evs
    };
    assert!(feed_all(&mut r, now, answer("cccc")).is_empty());
    assert!(r.colors().is_some());
    let later = now + LATE * 4;
    r.asked(later);
    assert!(feed_all(&mut r, later, answer("eeee")).is_empty());
    assert_eq!(r.colors(), Some((Rgb(0, 0, 0), Rgb(0xee, 0xee, 0xee))));
}
