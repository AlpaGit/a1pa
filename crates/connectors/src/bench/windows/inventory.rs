//! Lightweight private-desktop inventory for process preservation and application lifetime.

use super::{
    EnumDesktopWindows, GetClassNameW, GetWindowThreadProcessId, Handle, IsWindowVisible,
    SetLastError, desktop,
};
use std::{collections::HashSet, io};

pub(in crate::bench) fn has_windows() -> io::Result<bool> {
    inspect(None)
}

pub(in crate::bench) fn windowed(found: &mut HashSet<u32>) -> io::Result<()> {
    inspect(Some(found)).map(|_| ())
}

fn inspect(pids: Option<&mut HashSet<u32>>) -> io::Result<bool> {
    let held = desktop().lock().unwrap_or_else(|e| e.into_inner());
    let Some(desktop) = held.as_ref() else {
        return Ok(false);
    };
    struct Inventory<'a> {
        pids: Option<&'a mut HashSet<u32>>,
        found: bool,
    }
    let mut inventory = Inventory { pids, found: false };
    unsafe extern "system" fn each(window: Handle, context: isize) -> i32 {
        // SAFETY: EnumDesktopWindows borrows this stack inventory for its synchronous callback.
        let inventory = unsafe { &mut *(context as *mut Inventory<'_>) };
        // SAFETY: Windows validates enumerated handles; a disappeared window is ignored.
        if unsafe { IsWindowVisible(window) } == 0 {
            return 1;
        }
        let mut class = [0u16; 32];
        // SAFETY: the stack class buffer has the size supplied to Windows.
        let n = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
        if class[..n.max(0) as usize]
            .iter()
            .copied()
            .eq("ConsoleWindowClass".encode_utf16())
        {
            return 1;
        }
        let mut pid = 0;
        // SAFETY: pid is writable and a disappeared window supplies no owner.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        if pid == 0 {
            return 1;
        }
        inventory.found = true;
        if let Some(pids) = &mut inventory.pids {
            pids.insert(pid);
            1
        } else {
            0
        }
    }
    // SAFETY: our desktop remains owned under the lock, and the inventory outlives enumeration.
    unsafe { SetLastError(0) };
    let ok = unsafe {
        EnumDesktopWindows(
            desktop.handle as Handle,
            each,
            &mut inventory as *mut _ as isize,
        )
    };
    if ok == 0 && !(inventory.found && inventory.pids.is_none()) {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(0) {
            return Err(error);
        }
    }
    Ok(inventory.found)
}
