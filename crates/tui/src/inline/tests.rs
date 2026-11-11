//! The writer played in a small terminal (`vt`): rows written for good stay where they went,
//! the foot is painted where it stands, never shorter on screen, never in the last column, and
//! goes on a quit.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::vt::Vt;
use super::writer::{Paint, Writer};

/// Rows of `width` cells holding `lines`.
fn rows(lines: &[&str], width: u16) -> Buffer {
    let mut buf = Buffer::empty(Rect::new(0, 0, width, lines.len() as u16));
    for (y, l) in lines.iter().enumerate() {
        buf.set_string(0, y as u16, l, Style::new());
    }
    buf
}

/// Paints a frame and plays it; answers what was told.
fn paint(
    w: &mut Writer,
    vt: &mut Vt,
    above: &[&str],
    foot: Buffer,
    caret: Option<(u16, u16)>,
) -> Vec<u8> {
    let mut out = Vec::new();
    let above = rows(above, vt.w);
    let Ok(()) = w.paint(
        &mut out,
        Paint {
            wipe: false,
            above: &above,
            foot,
            caret,
            screen: vt.h,
        },
    ) else {
        panic!("a Vec takes every write");
    };
    vt.feed(&out);
    out
}

#[test]
fn rows_go_above_for_good_and_the_foot_is_painted_where_it_stands() {
    let mut vt = Vt::new(30, 8);
    // What the shell left: the line the command was typed on.
    vt.feed(b"$ a1pa-tui --inline\r\n");
    let mut w = Writer::default();
    let foot = rows(&[">_typing", "status"], 30);
    paint(&mut w, &mut vt, &["Title", "", "Hello"], foot, Some((2, 0)));
    assert_eq!(
        vt.lines()[..6],
        [
            "$ a1pa-tui --inline",
            "Title",
            "",
            "Hello",
            ">_typing",
            "status"
        ]
    );
    assert_eq!((vt.x, vt.y), (2, 4));
    assert!(vt.cursor_shown);

    // Only the foot changes: painted in place, the rows above untouched.
    let foot = rows(&[">_typed!", "status"], 30);
    paint(&mut w, &mut vt, &[], foot.clone(), None);
    assert_eq!(vt.lines()[3..6], ["Hello", ">_typed!", "status"]);
    // Nothing changed: nothing is told.
    assert!(paint(&mut w, &mut vt, &[], foot, None).is_empty());

    // More rows than the screen holds: the oldest go to the scrollback, in order.
    let many: Vec<String> = (0..10).map(|k| format!("line {k}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    paint(&mut w, &mut vt, &many, rows(&[">_", "status"], 30), None);
    let all = vt.all();
    let at = all.iter().position(|l| l == "Hello").expect("kept");
    assert_eq!(all[at + 1], "line 0");
    assert_eq!(all[at + 10], "line 9");
    assert_eq!(vt.lines()[6..], [">_", "status"]);
    assert!(!all.iter().any(|l| l == ">_typed!"), "the old foot went");

    // A foot that grows pushes what is above up; shrunk again, it keeps its rows on screen,
    // air above it, so the composer stays where it was; the thread fills the air.
    let tall = rows(&["dialog", "", "", "", ">_", "status"], 30);
    paint(&mut w, &mut vt, &[], tall, None);
    assert_eq!(vt.lines()[2..], ["dialog", "", "", "", ">_", "status"]);
    paint(
        &mut w,
        &mut vt,
        &[],
        rows(&[">_", "status"], 30),
        Some((2, 0)),
    );
    let lines = vt.lines();
    assert_eq!(lines[1], "line 9");
    assert!(lines[2..6].iter().all(String::is_empty));
    assert_eq!(lines[6..], [">_", "status"]);
    assert_eq!((vt.x, vt.y), (2, 6));
    let foot = rows(&[">_", "status"], 30);
    paint(&mut w, &mut vt, &["line 10", "line 11"], foot, None);
    let lines = vt.lines();
    assert_eq!(lines[1..4], ["line 9", "line 10", "line 11"]);
    assert_eq!(lines[6..], [">_", "status"]);

    // A quit takes the foot and its air off: what comes next follows the thread.
    let mut out = Vec::new();
    let Ok(()) = w.clear(&mut out) else {
        panic!("a Vec takes every write");
    };
    vt.feed(&out);
    assert_eq!(vt.lines()[3], "line 11");
    assert!(vt.lines()[4..].iter().all(String::is_empty));
    assert_eq!((vt.x, vt.y), (0, 4));
}

#[test]
fn the_last_column_is_never_written_its_color_erased_into_it() {
    let mut vt = Vt::new(10, 4);
    let mut w = Writer::default();
    let mut foot = Buffer::empty(Rect::new(0, 0, 10, 2));
    let panel = Style::new().bg(Color::Rgb(9, 9, 9));
    foot.set_string(0, 0, "abcdefghij", panel);
    foot.set_string(0, 1, "xyz", Style::new());
    let told = paint(&mut w, &mut vt, &[], foot, None);
    // The tenth character never reaches the terminal; the row's color fills its last column
    // (none under NO_COLOR, which the terminal's colors follow as the full screen's do).
    assert!(!String::from_utf8_lossy(&told).contains('j'));
    let buf = vt.buffer();
    assert_eq!(buf[(8, 0)].symbol(), "i");
    let erased = match crossterm::style::Colored::ansi_color_disabled_memoized() {
        true => Color::Reset,
        false => Color::Rgb(9, 9, 9),
    };
    assert_eq!(buf[(9, 0)].bg, erased);
    assert_eq!(vt.lines()[1], "xyz");
}

#[test]
fn a_wiped_screen_shows_the_rows_again_from_its_top() {
    let mut vt = Vt::new(20, 6);
    let mut w = Writer::default();
    paint(&mut w, &mut vt, &["a", "b", "c"], rows(&["foot"], 20), None);
    vt.resize(14, 6);
    let mut out = Vec::new();
    let above = rows(&["b", "c"], 14);
    let paint = Paint {
        wipe: true,
        above: &above,
        foot: rows(&["foot"], 14),
        caret: None,
        screen: 6,
    };
    let Ok(()) = w.paint(&mut out, paint) else {
        panic!("a Vec takes every write");
    };
    vt.feed(&out);
    assert_eq!(vt.lines()[..3], ["b", "c", "foot"]);
    assert!(vt.lines()[3..].iter().all(String::is_empty));
}
