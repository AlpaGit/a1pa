//! Opens the keys file as a text, whatever the system makes of `.toml`: with the application the
//! system gives `.toml` files, and where it gives none (a fresh Windows, where opening would fail
//! without a word), in Notepad; on macOS in the default text editor; elsewhere as the system
//! opens it. What to do is found off the window's thread (`how`, a registry query or a program
//! started); the window then does what is left (`finish`). A capture or a script never opens
//! anything: it says so in its log.

use std::path::Path;

use gpui::App;

/// What is left to do on the window's thread.
pub(super) enum How {
    /// The system's application for the file.
    System,
    /// Opened already.
    Done,
    /// Nothing opened it: its folder is shown. Only where a1pa starts a program of its own, which
    /// can fail; elsewhere the system's application is all there is.
    #[cfg(any(windows, target_os = "macos"))]
    Reveal,
}

/// Off the window's thread: opens `file` where that takes a program of its own, or says what
/// the window does.
pub(super) fn how(file: &Path) -> How {
    if crate::notify::scripted() {
        crate::notify::logged("opened: keys.toml");
        return How::Done;
    }
    imp::how(file)
}

/// On the window's thread: what `how` left to do.
pub(super) fn finish(how: How, file: &Path, cx: &mut App) {
    match how {
        How::System => cx.open_with_system(file),
        How::Done => {}
        #[cfg(any(windows, target_os = "macos"))]
        How::Reveal => cx.reveal_path(file),
    }
}

#[cfg(windows)]
mod imp {
    use std::path::Path;

    use super::How;

    #[link(name = "shlwapi")]
    unsafe extern "system" {
        fn AssocQueryStringW(
            flags: u32,
            what: u32,
            assoc: *const u16,
            extra: *const u16,
            out: *mut u16,
            out_len: *mut u32,
        ) -> i32;
    }

    /// Fails for an extension the system knows no application for, instead of naming the
    /// "Open with" picker.
    const ASSOCF_INIT_IGNOREUNKNOWN: u32 = 0x0000_0400;
    const ASSOCSTR_EXECUTABLE: u32 = 2;

    pub(super) fn how(file: &Path) -> How {
        if has_application(".toml") {
            return How::System;
        }
        // Notepad is on every Windows: the file opens as a text all the same.
        match std::process::Command::new("notepad.exe").arg(file).spawn() {
            Ok(_) => How::Done,
            Err(e) => {
                tracing::warn!("keys.toml could not be opened: {e}");
                How::Reveal
            }
        }
    }

    /// Whether the system gives files of `extension` an application to open them with.
    fn has_application(extension: &str) -> bool {
        // Built once per opening: the extension and the verb, as the system reads them.
        let ext: Vec<u16> = extension.encode_utf16().chain(Some(0)).collect();
        let verb: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
        let mut len: u32 = 0;
        // SAFETY: both strings are NUL-terminated and live for the call; a null output buffer
        // with a length of 0 asks only for the length, which the call writes to `len`, a valid
        // `u32` for the call's whole duration.
        let result = unsafe {
            AssocQueryStringW(
                ASSOCF_INIT_IGNOREUNKNOWN,
                ASSOCSTR_EXECUTABLE,
                ext.as_ptr(),
                verb.as_ptr(),
                std::ptr::null_mut(),
                &mut len,
            )
        };
        // S_OK, or S_FALSE (only the length asked): an application is named.
        (result == 0 || result == 1) && len > 0
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::path::Path;

    use super::How;

    pub(super) fn how(file: &Path) -> How {
        // `open -t`: the default text editor, whatever handles `.toml`; it returns at once,
        // waited for so that nothing is left behind.
        match std::process::Command::new("open")
            .arg("-t")
            .arg(file)
            .status()
        {
            Ok(status) if status.success() => How::Done,
            Ok(status) => {
                tracing::warn!("keys.toml could not be opened: {status}");
                How::Reveal
            }
            Err(e) => {
                tracing::warn!("keys.toml could not be opened: {e}");
                How::Reveal
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use std::path::Path;

    use super::How;

    pub(super) fn how(_file: &Path) -> How {
        How::System
    }
}
