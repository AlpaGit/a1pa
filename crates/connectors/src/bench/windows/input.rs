//! Input goes to the checked window's queue on its private desktop. No SendInput, cursor move,
//! foreground activation, clipboard replacement or desktop switch is used.

use std::ffi::c_void;
use std::io;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{
    Command, Dpi, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, Handle, Rect, checked,
    enter, failed,
};

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Default)]
struct GuiInfo {
    size: u32,
    flags: u32,
    active: Handle,
    focus: Handle,
    capture: Handle,
    menu_owner: Handle,
    move_size: Handle,
    caret: Handle,
    caret_rect: Rect,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn AttachThreadInput(from: u32, to: u32, attach: i32) -> i32;
    fn GetGUIThreadInfo(thread: u32, info: *mut GuiInfo) -> i32;
    fn GetAncestor(window: Handle, flags: u32) -> Handle;
    fn IsWindowEnabled(window: Handle) -> i32;
    fn ScreenToClient(window: Handle, point: *mut Point) -> i32;
    fn MapWindowPoints(from: Handle, to: Handle, points: *mut Point, count: u32) -> i32;
    fn ChildWindowFromPointEx(parent: Handle, point: Point, flags: u32) -> Handle;
    fn GetKeyboardState(keys: *mut u8) -> i32;
    fn SetKeyboardState(keys: *const u8) -> i32;
    fn PeekMessageW(message: *mut c_void, window: Handle, min: u32, max: u32, remove: u32) -> i32;
    fn SendMessageTimeoutW(
        window: Handle,
        message: u32,
        w: usize,
        l: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
    fn PostMessageW(window: Handle, message: u32, w: usize, l: isize) -> i32;
}

// Attaching input queues temporarily shares keyboard state. Serialize every bench action,
// including other conversations, so one request cannot restore another request's modifiers.
static INPUT: Mutex<Vec<PendingFocus>> = Mutex::new(Vec::new());

// Only unacknowledged focus changes need storage. A later action removes resolved or destroyed
// windows, so a delayed click can never make the following text enter the old field silently.
struct PendingFocus {
    root: usize,
    thread: u32,
    pid: u32,
    before: usize,
    expected: Option<usize>,
}

impl PendingFocus {
    fn new(root: Handle, before: Handle, expected: Option<Handle>) -> Self {
        let mut pid = 0;
        // SAFETY: this is the checked root's current identity, retained only until acknowledged.
        let thread = unsafe { GetWindowThreadProcessId(root, &mut pid) };
        Self {
            root: root as usize,
            thread,
            pid,
            before: before as usize,
            expected: expected.map(|h| h as usize),
        }
    }

    fn alive(&self) -> bool {
        let mut pid = 0;
        // SAFETY: querying a disappeared HWND returns zero, without dereferencing target memory.
        let thread = unsafe { GetWindowThreadProcessId(self.root as Handle, &mut pid) };
        thread == self.thread && pid == self.pid
    }

    fn resolved(&self) -> bool {
        let Some(focus) = focus_of(self.thread) else {
            return false;
        };
        if let Some(expected) = self.expected {
            focus as usize == expected
                // A button can move immediately into its own modal loop instead of retaining focus.
                || (button(expected as Handle)
                    // SAFETY: both HWNDs belong to the checked root's pending operation.
                    && unsafe { IsWindowEnabled(self.root as Handle) } == 0)
        } else {
            !focus.is_null() && focus as usize != self.before
        }
    }
}

fn focus_pending() -> io::Error {
    io::Error::new(
        io::ErrorKind::WouldBlock,
        "The bench window has not acknowledged the focus change. Wait or click the intended control again before typing.",
    )
}

struct Attached {
    from: u32,
    to: u32,
    keys: [u8; 256],
}

impl Drop for Attached {
    fn drop(&mut self) {
        // SAFETY: the paired input queues are still valid; detach even after a failed message.
        unsafe {
            SetKeyboardState(self.keys.as_ptr());
            AttachThreadInput(self.from, self.to, 0);
        }
    }
}

fn send(window: Handle, message: u32, w: usize, l: isize) -> io::Result<()> {
    let mut result = 0;
    // SAFETY: all arguments are integer message data; no borrowed pointer is sent cross-process.
    // SMTO_ABORTIFHUNG bounds an unresponsive target without injecting global input.
    if unsafe { SendMessageTimeoutW(window, message, w, l, 2, 1000, &mut result) } == 0 {
        return Err(failed("SendMessageTimeoutW"));
    }
    Ok(())
}

fn packed(point: Point) -> isize {
    ((point.y & 0xffff) << 16 | (point.x & 0xffff)) as isize
}

fn post(window: Handle, message: u32, w: usize, l: isize) -> io::Result<()> {
    // SAFETY: integer-only messages enter the checked private window's own queue. Running its
    // real message loop preserves dialog preprocessing and does not wait for a modal handler.
    if unsafe { PostMessageW(window, message, w, l) } == 0 {
        return Err(failed("PostMessageW"));
    }
    Ok(())
}

fn class_is(window: Handle, name: &str) -> bool {
    let mut class = [0u16; 128];
    // SAFETY: a bounded stack buffer; a window gone meanwhile simply returns zero.
    let n = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    class[..n.max(0) as usize]
        .iter()
        .copied()
        .eq(name.encode_utf16())
}

fn class_starts(window: Handle, prefix: &str) -> bool {
    let mut class = [0u16; 128];
    // SAFETY: a bounded stack buffer; no target memory is read through this HWND.
    let n = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    class[..n.max(0) as usize]
        .iter()
        .copied()
        .take(prefix.len())
        .eq(prefix.encode_utf16())
}

fn managed(window: Handle) -> bool {
    class_starts(window, "WindowsForms10.")
}
fn button(window: Handle) -> bool {
    class_is(window, "Button") || class_starts(window, "WindowsForms10.BUTTON.")
}
fn edit(window: Handle) -> bool {
    class_is(window, "Edit") || class_starts(window, "WindowsForms10.EDIT.")
}

fn focus_of(thread: u32) -> Option<Handle> {
    let mut info = GuiInfo {
        size: std::mem::size_of::<GuiInfo>() as u32,
        ..GuiInfo::default()
    };
    // SAFETY: the target's input queue and exact-size writable GUITHREADINFO are valid.
    (unsafe { GetGUIThreadInfo(thread, &mut info) } != 0).then_some(info.focus)
}

fn wait_focus(pending: &PendingFocus) -> bool {
    let deadline = Instant::now() + Duration::from_millis(100);
    loop {
        if pending.resolved() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        // Only the private queue's focus transition is awaited, with a fixed deadline. No
        // application handler executes on this worker and cannot hold the input lock forever.
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn click(root: Handle, x: u32, y: u32, pending: &mut Vec<PendingFocus>) -> io::Result<()> {
    // SAFETY: root has been checked for this private desktop and process identity.
    let thread = unsafe { GetWindowThreadProcessId(root, std::ptr::null_mut()) };
    let before = focus_of(thread);
    let mut rect = Rect::default();
    // SAFETY: checked window and writable RECT, in the same DPI context as its capture.
    if unsafe { GetWindowRect(root, &mut rect) } == 0 {
        return Err(failed("GetWindowRect"));
    }
    if x >= (rect.right - rect.left) as u32 || y >= (rect.bottom - rect.top) as u32 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "The click is outside the captured window.",
        ));
    }
    let mut point = Point {
        x: rect.left + x as i32,
        y: rect.top + y as i32,
    };
    // SAFETY: writable point and the checked window's client origin.
    if unsafe { ScreenToClient(root, &mut point) } == 0 {
        return Err(failed("ScreenToClient"));
    }
    let mut child = root;
    loop {
        // SAFETY: hit testing remains inside this root, excluding invisible, disabled and
        // transparent children. The point is in the current child's coordinate space.
        let next = unsafe { ChildWindowFromPointEx(child, point, 7) };
        if next.is_null() || next == child {
            break;
        }
        // SAFETY: one writable point, converted only within the checked window's tree.
        unsafe { MapWindowPoints(child, next, &mut point, 1) };
        child = next;
    }
    // The target performs its own focus change while processing the click. Calling SetFocus
    // cross-thread could synchronously enter an arbitrary focus handler and never return.
    post(child, 0x200, 0, packed(point))?;
    post(child, 0x201, 1, packed(point))?;
    post(child, 0x202, 0, packed(point))?;
    pending.retain(|p| p.root != root as usize);
    if let Some(before) = before
        && child != before
        && (edit(child) || button(child))
    {
        // The next Text request must observe this control's focus, not the previous field.
        let change = PendingFocus::new(root, before, Some(child));
        if !wait_focus(&change) {
            // One small entry owns the unresolved identity until a later request observes it.
            pending.push(change);
            return Err(focus_pending());
        }
    }
    Ok(())
}

pub(in crate::bench) fn act(owner: &str, command: &Command) -> io::Result<()> {
    // A fresh thread has no windows or hooks. Binding a tokio worker to another desktop would
    // change the meaning of later unrelated work on that worker. The borrowed inputs need no copy.
    std::thread::scope(|scope| scope.spawn(|| on_desktop(owner, command)).join())
        .map_err(|_| io::Error::other("The bench input worker stopped."))?
}

fn on_desktop(owner: &str, command: &Command) -> io::Result<()> {
    let mut pending = INPUT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    enter(owner)?;
    let id = match command {
        Command::Click { window, .. }
        | Command::Text { window, .. }
        | Command::Key { window, .. }
        | Command::Close { window } => *window,
        Command::List | Command::Capture { .. } => return Ok(()),
    };
    let root = checked(owner, id)?;
    pending.retain(|p| p.alive() && !p.resolved());
    let _dpi = Dpi::for_window(root);
    // SAFETY: checked only accepted a window on this conversation's private desktop.
    let target = unsafe { GetWindowThreadProcessId(root, std::ptr::null_mut()) };
    if let Command::Click { x, y, .. } = command {
        return click(root, *x, *y, &mut pending);
    }
    if matches!(command, Command::Close { .. }) {
        // SAFETY: WM_CLOSE has no borrowed data and only reaches the checked private window.
        if unsafe { PostMessageW(root, 0x10, 0, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        return Ok(());
    }
    if pending.iter().any(|p| p.root == root as usize) {
        return Err(focus_pending());
    }
    // SAFETY: a sufficiently large, aligned MSG buffer; this creates the worker's message queue.
    let mut message = [0usize; 8];
    unsafe { PeekMessageW(message.as_mut_ptr().cast(), std::ptr::null_mut(), 0, 0, 0) };
    // SAFETY: both threads belong to this private desktop. This shares key state only with that
    // target, and is always detached by Attached. No thread of the user's desktop is attached.
    let current = unsafe { GetCurrentThreadId() };
    if unsafe { AttachThreadInput(current, target, 1) } == 0 {
        return Err(failed("AttachThreadInput"));
    }
    let mut attached = Attached {
        from: current,
        to: target,
        keys: [0; 256],
    };
    // SAFETY: the complete key-state buffer belongs to this worker.
    if unsafe { GetKeyboardState(attached.keys.as_mut_ptr()) } == 0 {
        return Err(failed("GetKeyboardState"));
    }
    let mut info = GuiInfo {
        size: std::mem::size_of::<GuiInfo>() as u32,
        ..GuiInfo::default()
    };
    // SAFETY: writable GUITHREADINFO of the exact size required by Win32.
    let has_focus = unsafe { GetGUIThreadInfo(target, &mut info) } != 0
        && !info.focus.is_null()
        // SAFETY: a returned HWND may have disappeared; that only yields a null ancestor.
        && unsafe { GetAncestor(info.focus, 2) } == root;
    let focus = if has_focus { info.focus } else { root };
    match command {
        Command::Text { text, .. } => {
            for c in text.encode_utf16() {
                send(focus, 0x102, c as usize, 1)?;
            }
            Ok(())
        }
        Command::Key { key, .. } => {
            let (code, modifiers) = key_code(key)?;
            let plain = modifiers.iter().all(Option::is_none);
            let alt_only = modifiers == [None, None, Some(0x12)];
            if alt_only && code == 0x73 {
                return post(root, 0x112, 0xf060, 0); // WM_SYSCOMMAND SC_CLOSE.
            }
            if alt_only
                && ((b'A' as u16..=b'Z' as u16).contains(&code)
                    || (b'0' as u16..=b'9' as u16).contains(&code))
            {
                // WM_SYSCHAR carries the mnemonic itself. No temporary Alt state survives an
                // asynchronous post, even when the target reads its queue much later.
                return post(focus, 0x106, code as usize, 1 | (1 << 29));
            }
            if code == 9 && modifiers == [Some(0x10), None, None] {
                if class_is(root, "#32770") {
                    post(root, 0x28, 1, 0)?; // WM_NEXTDLGCTL, previous tab stop.
                    let change = PendingFocus::new(root, focus, None);
                    if !wait_focus(&change) {
                        pending.push(change);
                        return Err(focus_pending());
                    }
                    return Ok(());
                }
                if managed(root) {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "Shift+Tab is not available for this app. Use Tab or click the preceding control.",
                    ));
                }
            }
            if plain && code == 13 && button(focus) {
                return post(focus, 0xf5, 0, 0); // BM_CLICK executes on the target's own thread.
            }
            if plain && code == 27 && class_is(root, "#32770") {
                return post(root, 0x111, 2, 0); // WM_COMMAND IDCANCEL, handled by this dialog.
            }
            if plain
                && (managed(root)
                    || class_is(root, "#32770")
                    || class_is(focus, "Edit")
                    || class_is(focus, "Button"))
            {
                // No modifier state is changed for queued keys. The real target loop performs
                // WinForms/dialog preprocessing, and owns any resulting modal handler.
                post(focus, 0x100, code as usize, 1)?;
                post(focus, 0x101, code as usize, 0xc000_0001u32 as isize)?;
                if code == 9 {
                    let change = PendingFocus::new(root, focus, None);
                    if !wait_focus(&change) {
                        pending.push(change);
                        return Err(focus_pending());
                    }
                }
                return Ok(());
            }
            if code == b'A' as u16 && modifiers == [None, Some(0x11), None] {
                let mut class = [0u16; 128];
                // SAFETY: GetClassName writes at most this buffer's length; the HWND was
                // obtained from this private input queue. No target memory is dereferenced.
                let n = unsafe { GetClassNameW(focus, class.as_mut_ptr(), class.len() as i32) };
                let class = &class[..n.max(0) as usize];
                let managed = "WindowsForms10.EDIT.";
                let edit = class.iter().copied().eq("Edit".encode_utf16())
                    || class
                        .iter()
                        .copied()
                        .take(managed.len())
                        .eq(managed.encode_utf16());
                if edit {
                    // Standard edit controls expose select-all directly. WinForms handles
                    // Ctrl+A before DispatchMessage, a path synchronous WM_KEYDOWN bypasses.
                    return send(focus, 0xB1, 0, -1); // EM_SETSEL.
                }
            }
            let mut keys = attached.keys;
            for modifier in [0x10, 0x11, 0x12] {
                keys[modifier] = 0;
            }
            for modifier in modifiers.into_iter().flatten() {
                keys[modifier as usize] = 0x80;
            }
            // SAFETY: the state is shared only with the checked private target queue.
            if unsafe { SetKeyboardState(keys.as_ptr()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let alt = modifiers[2].is_some();
            let context = if alt { 1isize << 29 } else { 0 };
            send(
                focus,
                if alt { 0x104 } else { 0x100 },
                code as usize,
                1 | context,
            )?;
            // The target's message loop does not TranslateMessage for a synchronous WM_KEYDOWN.
            if modifiers.iter().all(Option::is_none) && matches!(code, 8 | 9 | 13 | 27 | 32) {
                send(focus, 0x102, code as usize, 1)?;
            }
            send(
                focus,
                if alt { 0x105 } else { 0x101 },
                code as usize,
                0xc000_0001u32 as isize | context,
            )
        }
        _ => Ok(()),
    }
}

fn key_code(key: &str) -> io::Result<(u16, [Option<u8>; 3])> {
    let mut modifiers = [None; 3];
    let mut parts = key.split('+').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_some() {
            match part {
                "Shift" | "shift" => modifiers[0] = Some(0x10),
                "Ctrl" | "ctrl" | "Control" => modifiers[1] = Some(0x11),
                "Alt" | "alt" => modifiers[2] = Some(0x12),
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Use Ctrl, Alt or Shift before a key.",
                    ));
                }
            }
        } else {
            let code = match part {
                "Enter" | "enter" => 13,
                "Tab" | "tab" => 9,
                "Escape" | "escape" | "Esc" => 27,
                "Backspace" | "backspace" => 8,
                "Delete" | "delete" => 46,
                "Space" | "space" => 32,
                "Left" | "left" => 37,
                "Up" | "up" => 38,
                "Right" | "right" => 39,
                "Down" | "down" => 40,
                "Home" | "home" => 36,
                "End" | "end" => 35,
                "PageUp" | "pageup" => 33,
                "PageDown" | "pagedown" => 34,
                s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
                    s.as_bytes()[0].to_ascii_uppercase() as u16
                }
                s if s.starts_with('F')
                    && s[1..].parse::<u16>().is_ok_and(|n| (1..=24).contains(&n)) =>
                {
                    0x6f + s[1..].parse::<u16>().map_err(io::Error::other)?
                }
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Unknown bench key. Use named keys, letters or F1 to F24.",
                    ));
                }
            };
            return Ok((code, modifiers));
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "Missing bench key.",
    ))
}
