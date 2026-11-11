//! Whether the system asks for no animations (Windows: "Show animations" turned off), read the
//! same by the window and the terminal (AGENTS.md §4: the setting is respected). Elsewhere, not
//! known yet: they play.

pub fn reduced() -> bool {
    platform::reduced()
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, value: *mut c_void, ini: u32) -> i32;
    }

    /// SPI_GETCLIENTAREAANIMATION: whether the system shows animations.
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;

    pub(super) fn reduced() -> bool {
        let mut on: i32 = 1;
        // SAFETY: the action writes one BOOL through the pointer, to a local that outlives the
        // call; nothing else is read or written.
        let read = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                &mut on as *mut i32 as *mut c_void,
                0,
            )
        };
        read != 0 && on == 0
    }
}

#[cfg(not(windows))]
mod platform {
    pub(super) fn reduced() -> bool {
        false
    }
}
