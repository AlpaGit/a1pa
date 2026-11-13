//! Scripted input for screenshots and visual checks: keys, typing and clicks played inside the
//! app. Keys go through GPUI's own dispatch; clicks are posted to the app's own window. Nothing
//! goes through the system's keyboard or mouse, so the person using the machine keeps their
//! focus and their cursor.
//!
//! `A1PA_SCRIPT` holds the steps, separated by `|`:
//! - `wait:ms`;
//! - `keys:ctrl-shift-g enter` (GPUI keystrokes, separated by spaces);
//! - `type:some text`;
//! - `move:x,y`, `click:x,y` and `rclick:x,y` (the right button), in logical pixels from the
//!   window's top-left corner; `press:x,y`, `drag:x,y` and `release:x,y`, the left button held
//!   down, moved while held, let go (a drag);
//! - `hold:ctrl` (modifiers held down, `hold:` alone lets them all go), as the system tells the
//!   window a modifier changed;
//! - `drop:C:\a.png;C:\b.pdf`, files dropped on the window, as the system drops them;
//! - `syskey:alt-space`, a key with Alt as the system hands it: a line of the file named by
//!   `A1PA_SCRIPT_LOG` says whether the app kept it (`app`) or left it to the system
//!   (`system`), which then opens the window's menu;
//! - `close:` asks the window to close as its close button does, and `reopen:` shows it again as
//!   the sign of a1pa working in the background does (`background`);
//! - `wheel:x,y,n`, the wheel turned `n` notches at (x, y), up (toward older messages) when
//!   positive; a fraction of a notch is what a precise touchpad sends, a little at a time;
//! - `paste:C:/big.txt`, the file's words pasted into the composer as a paste brings them (a long
//!   one folds), and `paste_plain:C:/big.txt` as Cmd/Ctrl+Shift+V keeps them, in line: never
//!   through the system's clipboard.
//!
//! When the steps are done, the file named by `A1PA_SCRIPT_DONE` is written, if set.

use std::time::Duration;

use gpui::{AnyWindowHandle, App, AppContext, Keystroke, Modifiers};

#[derive(Debug, PartialEq)]
enum Step {
    Wait(u64),
    Keys(Vec<String>),
    Type(String),
    Move(f32, f32),
    Click(f32, f32),
    /// A click of the right button.
    RightClick(f32, f32),
    /// The left button pressed, moved while held, let go.
    Press(f32, f32),
    Drag(f32, f32),
    Release(f32, f32),
    /// Modifiers now held down (none: all let go).
    Hold(Modifiers),
    /// Files dropped on the window.
    Drop(Vec<std::path::PathBuf>),
    /// A key with Alt as the system hands it: kept by the app, or left to the system.
    SysKey(String),
    /// The wheel turned at (x, y), in notches (up when positive).
    Wheel(f32, f32, f32),
    /// The window asked to close as its close button asks it, and shown again as the sign's Open
    /// shows it (`background`).
    Close,
    Reopen,
    /// A file's words pasted into the composer: folded when long, or kept in line (plain).
    Paste {
        path: std::path::PathBuf,
        plain: bool,
    },
}

/// The modifiers of `ctrl-shift` (and `secondary`, as the keymap says it).
fn held(arg: &str) -> Modifiers {
    let mut m = Modifiers::default();
    for part in arg.split(['-', '+']).map(str::trim) {
        match part {
            "ctrl" | "control" => m.control = true,
            "shift" => m.shift = true,
            "alt" => m.alt = true,
            "cmd" | "platform" => m.platform = true,
            "secondary" => {
                let s = Modifiers::secondary_key();
                m.control |= s.control;
                m.platform |= s.platform;
            }
            _ => {}
        }
    }
    m
}

fn parse(script: &str) -> Vec<Step> {
    script
        .split('|')
        .filter_map(|step| {
            let (kind, arg) = step.split_once(':')?;
            let xy = || {
                let (x, y) = arg.split_once(',')?;
                Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
            };
            match kind.trim() {
                "wait" => arg.trim().parse().ok().map(Step::Wait),
                "keys" => Some(Step::Keys(
                    arg.split_whitespace().map(str::to_string).collect(),
                )),
                "type" => Some(Step::Type(arg.to_string())),
                "move" => xy().map(|(x, y)| Step::Move(x, y)),
                "click" => xy().map(|(x, y)| Step::Click(x, y)),
                "rclick" => xy().map(|(x, y)| Step::RightClick(x, y)),
                "press" => xy().map(|(x, y)| Step::Press(x, y)),
                "drag" => xy().map(|(x, y)| Step::Drag(x, y)),
                "release" => xy().map(|(x, y)| Step::Release(x, y)),
                "hold" => Some(Step::Hold(held(arg))),
                "drop" => Some(Step::Drop(
                    arg.split(';').map(|p| p.trim().into()).collect(),
                )),
                "syskey" => Some(Step::SysKey(arg.trim().to_string())),
                "close" => Some(Step::Close),
                "reopen" => Some(Step::Reopen),
                "paste" | "paste_plain" => Some(Step::Paste {
                    path: arg.trim().into(),
                    plain: kind.trim() == "paste_plain",
                }),
                "wheel" => {
                    let mut parts = arg.split(',').map(|p| p.trim().parse::<f32>());
                    match (parts.next(), parts.next(), parts.next()) {
                        (Some(Ok(x)), Some(Ok(y)), Some(Ok(n))) => Some(Step::Wheel(x, y, n)),
                        _ => None,
                    }
                }
                _ => None,
            }
        })
        .collect()
}

/// Plays `A1PA_SCRIPT` in the window, if set.
pub fn start(window: AnyWindowHandle, cx: &mut App) {
    let Ok(script) = std::env::var("A1PA_SCRIPT") else {
        return;
    };
    let done = std::env::var("A1PA_SCRIPT_DONE").ok();
    let log = std::env::var("A1PA_SCRIPT_LOG").ok();
    let steps = parse(&script);
    cx.spawn(async move |cx| {
        let mut left = false;
        for step in steps {
            if let Step::Wait(ms) = step {
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
                // The window took the real cursor's place as its pointer when it was created,
                // where it stood before being moved away: a hover nobody made. Once it is shown,
                // the pointer leaves it.
                if !left {
                    left = true;
                    pointer::post(-1., -1., None);
                }
                continue;
            }
            // A paste's file, read beside the UI thread before the step plays (AGENTS.md §8).
            let pasted = match &step {
                Step::Paste { path, .. } => {
                    // Owned: the read runs on another thread.
                    let path = path.clone();
                    Some(
                        cx.background_spawn(async move { std::fs::read(path) })
                            .await,
                    )
                }
                _ => None,
            };
            let played = cx.update_window(window, |_, window, cx| match &step {
                Step::Keys(keys) => {
                    for k in keys {
                        if let Ok(ks) = Keystroke::parse(k) {
                            window.dispatch_keystroke(ks, cx);
                        }
                    }
                }
                Step::Type(text) => {
                    for c in text.chars() {
                        let key = if c == ' ' {
                            "space".to_string()
                        } else {
                            c.to_lowercase().to_string()
                        };
                        window.dispatch_keystroke(
                            Keystroke {
                                modifiers: Modifiers::default(),
                                key,
                                key_char: Some(c.to_string()),
                            },
                            cx,
                        );
                    }
                }
                Step::Move(x, y) => {
                    pointer::post(*x * window.scale_factor(), *y * window.scale_factor(), None)
                }
                Step::Click(x, y) => pointer::post(
                    *x * window.scale_factor(),
                    *y * window.scale_factor(),
                    Some(pointer::Button::Left),
                ),
                Step::RightClick(x, y) => pointer::post(
                    *x * window.scale_factor(),
                    *y * window.scale_factor(),
                    Some(pointer::Button::Right),
                ),
                Step::Press(x, y) | Step::Drag(x, y) | Step::Release(x, y) => {
                    let held = match step {
                        Step::Press(..) => pointer::Held::Down,
                        Step::Drag(..) => pointer::Held::Moved,
                        _ => pointer::Held::Up,
                    };
                    pointer::hold(*x * window.scale_factor(), *y * window.scale_factor(), held)
                }
                // What the window does when the system says the modifiers changed.
                Step::Hold(modifiers) => {
                    let ev = gpui::ModifiersChangedEvent {
                        modifiers: *modifiers,
                        capslock: Default::default(),
                    };
                    if let Some(Some(ws)) = window.root::<crate::workspace::Workspace>() {
                        ws.update(cx, |w, cx| w.modifiers_changed(&ev, window, cx));
                    }
                }
                Step::Drop(paths) => {
                    if let Some(Some(ws)) = window.root::<crate::workspace::Workspace>() {
                        // Copied: the step stays the script's.
                        ws.update(cx, |w, cx| w.drop_files(paths.clone(), window, cx));
                    }
                }
                Step::SysKey(key) => {
                    if let Ok(keystroke) = Keystroke::parse(key) {
                        // True when an element kept it: the system then never sees it.
                        let kept = window.dispatch_keystroke(keystroke, cx);
                        told(&log, &format!("syskey {key}: {}", whose(!kept)));
                    }
                }
                Step::Close => crate::background::ask_close(window, cx),
                Step::Reopen => crate::background::reopen(window, cx),
                Step::Wheel(x, y, n) => {
                    pointer::wheel(*x * window.scale_factor(), *y * window.scale_factor(), *n)
                }
                Step::Paste { path, plain } => match pasted {
                    None => {}
                    Some(Ok(bytes)) => {
                        // Owned: the paste's words, as a clipboard's text would bring them.
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        if let Some(Some(ws)) = window.root::<crate::workspace::Workspace>() {
                            ws.update(cx, |w, cx| w.paste_words(text, *plain, window, cx));
                        }
                    }
                    Some(Err(e)) => told(&log, &format!("paste {}: {e}", path.display())),
                },
                Step::Wait(_) => {}
            });
            if played.is_err() {
                break;
            }
            // Lets the frame after each step draw before the next one.
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
        }
        // The frames timed while the steps played (`A1PA_FRAMES`), before the window goes.
        crate::frames::write();
        if let Some(path) = done {
            let _ = std::fs::write(path, b"done");
        }
    })
    .detach();
}

/// Who an input went to: the app kept it, or left it to the system.
fn whose(left: bool) -> &'static str {
    if left { "system" } else { "app" }
}

/// A line of the script's log, if one is asked for: a check's outcome, read by the tool that
/// ran the script.
fn told(log: &Option<String>, line: &str) {
    use std::io::Write;
    let Some(path) = log else { return };
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path);
    if let Ok(mut file) = file {
        let _ = writeln!(file, "{line}");
    }
}

/// The pointer, posted to the app's own window as the system would send it (AGENTS.md §10: one
/// module per platform).
#[cfg(windows)]
mod pointer {
    use std::ffi::c_void;

    type Hwnd = *mut c_void;

    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumThreadWindows(
            thread: u32,
            f: unsafe extern "system" fn(Hwnd, isize) -> i32,
            data: isize,
        ) -> i32;
        fn IsWindowVisible(h: Hwnd) -> i32;
        fn GetClientRect(h: Hwnd, r: *mut Rect) -> i32;
        fn PostMessageW(h: Hwnd, msg: u32, w: usize, l: isize) -> i32;
        fn ClientToScreen(h: Hwnd, p: *mut Point) -> i32;
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    /// The largest visible window of this thread: the app's main window (GPUI runs on it).
    fn main_window() -> Option<Hwnd> {
        unsafe extern "system" fn each(h: Hwnd, data: isize) -> i32 {
            // SAFETY: `data` is the address of the `(Hwnd, i64)` that `main_window` keeps alive
            // for the whole enumeration, which runs synchronously on this thread; `h` is a window
            // handle the system just gave.
            unsafe {
                let best = &mut *(data as *mut (Hwnd, i64));
                let mut r = Rect::default();
                if IsWindowVisible(h) != 0 && GetClientRect(h, &mut r) != 0 {
                    let area = i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
                    if area > best.1 {
                        *best = (h, area);
                    }
                }
            }
            1
        }
        let mut best: (Hwnd, i64) = (std::ptr::null_mut(), 0);
        // SAFETY: the callback only reads the handles it is given and writes `best`, which
        // outlives the call.
        unsafe { EnumThreadWindows(GetCurrentThreadId(), each, &mut best as *mut _ as isize) };
        (!best.0.is_null()).then_some(best.0)
    }

    /// A mouse button a script clicks.
    #[derive(Clone, Copy)]
    pub(crate) enum Button {
        Left,
        Right,
    }

    /// A move to (x, y), in device pixels of the client area, and a click there if asked.
    pub(super) fn post(x: f32, y: f32, click: Option<Button>) {
        const MOUSE_MOVE: u32 = 0x0200;
        // WM_LBUTTONDOWN, WM_LBUTTONUP and MK_LBUTTON; then the right button's.
        const LEFT: (u32, u32, usize) = (0x0201, 0x0202, 0x0001);
        const RIGHT: (u32, u32, usize) = (0x0204, 0x0205, 0x0002);
        let Some(h) = main_window() else { return };
        let at = ((y as i32 & 0xffff) << 16 | (x as i32 & 0xffff)) as isize;
        // SAFETY: `h` is a live window of this thread; posting only queues the messages.
        unsafe {
            PostMessageW(h, MOUSE_MOVE, 0, at);
            if let Some(button) = click {
                let (down, up, held) = match button {
                    Button::Left => LEFT,
                    Button::Right => RIGHT,
                };
                PostMessageW(h, down, held, at);
                PostMessageW(h, up, 0, at);
            }
        }
    }

    /// The left button in a drag: pressed, moved while held, let go.
    #[derive(Clone, Copy)]
    pub(crate) enum Held {
        Down,
        Moved,
        Up,
    }

    /// The left button pressed, moved while held or let go at (x, y), device pixels of the
    /// client area.
    pub(super) fn hold(x: f32, y: f32, held: Held) {
        const MOUSE_MOVE: u32 = 0x0200;
        const DOWN: u32 = 0x0201;
        const UP: u32 = 0x0202;
        const MK_LBUTTON: usize = 0x0001;
        let Some(h) = main_window() else { return };
        let at = ((y as i32 & 0xffff) << 16 | (x as i32 & 0xffff)) as isize;
        // SAFETY: `h` is a live window of this thread; posting only queues the messages.
        unsafe {
            match held {
                Held::Down => {
                    PostMessageW(h, MOUSE_MOVE, 0, at);
                    PostMessageW(h, DOWN, MK_LBUTTON, at);
                }
                Held::Moved => {
                    PostMessageW(h, MOUSE_MOVE, MK_LBUTTON, at);
                }
                Held::Up => {
                    PostMessageW(h, UP, 0, at);
                }
            }
        }
    }

    /// The wheel turned `notches` at (x, y), device pixels of the client area: one notch is the
    /// system's 120 units, a fraction a precise touchpad's small step. Posted to the window as
    /// the system sends it, with the point on the screen (the window reads it back).
    pub(super) fn wheel(x: f32, y: f32, notches: f32) {
        const MOUSE_WHEEL: u32 = 0x020A;
        let Some(h) = main_window() else { return };
        let mut p = Point {
            x: x as i32,
            y: y as i32,
        };
        // SAFETY: `h` is a live window of this thread and `p` outlives the call.
        if unsafe { ClientToScreen(h, &mut p) } == 0 {
            return;
        }
        let delta = (notches * 120.).round() as i32 as i16 as u16 as usize;
        let at = ((p.y & 0xffff) << 16 | (p.x & 0xffff)) as isize;
        // SAFETY: `h` is a live window of this thread; posting only queues the message.
        unsafe {
            PostMessageW(h, MOUSE_WHEEL, delta << 16, at);
        }
    }
}

#[cfg(not(windows))]
mod pointer {
    /// A mouse button a script clicks.
    #[derive(Clone, Copy)]
    pub(crate) enum Button {
        Left,
        Right,
    }

    /// The left button in a drag: pressed, moved while held, let go.
    #[derive(Clone, Copy)]
    pub(crate) enum Held {
        Down,
        Moved,
        Up,
    }

    /// Elsewhere the scripted pointer is not played yet; keys still are.
    pub(super) fn post(_x: f32, _y: f32, _click: Option<Button>) {}

    pub(super) fn hold(_x: f32, _y: f32, _held: Held) {}

    pub(super) fn wheel(_x: f32, _y: f32, _notches: f32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps() {
        assert_eq!(
            parse(
                "wait:500|keys:ctrl-k enter|type:hello world|click:10,20.5|bogus|move:1,2|rclick:3,4|syskey:alt-space|press:1,1|drag:5,1|release:5,1|wheel:600,400,-0.25|wheel:1,2|paste:C:/a.txt|paste_plain: b.txt"
            ),
            vec![
                Step::Wait(500),
                Step::Keys(vec!["ctrl-k".into(), "enter".into()]),
                Step::Type("hello world".into()),
                Step::Click(10., 20.5),
                Step::Move(1., 2.),
                Step::RightClick(3., 4.),
                Step::SysKey("alt-space".into()),
                Step::Press(1., 1.),
                Step::Drag(5., 1.),
                Step::Release(5., 1.),
                Step::Wheel(600., 400., -0.25),
                Step::Paste {
                    path: "C:/a.txt".into(),
                    plain: false
                },
                Step::Paste {
                    path: "b.txt".into(),
                    plain: true
                },
            ]
        );
    }
}
