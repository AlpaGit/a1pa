//! Whether the machine runs on its battery: what is read at rest is read less often then
//! (AGENTS.md §10: each platform in its module).

/// Whether the machine runs on its battery now. Unknown (a desktop, a system that does not
/// say): no.
pub(crate) fn on_battery() -> bool {
    platform::on_battery()
}

#[cfg(windows)]
mod platform {
    /// SYSTEM_POWER_STATUS.
    #[repr(C)]
    #[derive(Default)]
    struct PowerStatus {
        ac_line: u8,
        battery_flag: u8,
        battery_percent: u8,
        system_status: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemPowerStatus(status: *mut PowerStatus) -> i32;
    }

    pub(super) fn on_battery() -> bool {
        let mut status = PowerStatus::default();
        // SAFETY: `status` has the layout of SYSTEM_POWER_STATUS (repr(C), same fields in the
        // same order) and outlives the call, which only writes into it.
        let read = unsafe { GetSystemPowerStatus(&mut status) } != 0;
        // ACLineStatus: 0 offline, 1 online, 255 unknown.
        read && status.ac_line == 0
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::fs;

    /// On battery when a battery says it is discharging (a laptop charging over USB-C has no
    /// mains supply online, yet is not on battery).
    pub(super) fn on_battery() -> bool {
        let Ok(dir) = fs::read_dir("/sys/class/power_supply") else {
            return false;
        };
        // Each file is a word: read into a String, the only way `fs` reads text; an unreadable
        // one counts as saying nothing.
        let says = |path: std::path::PathBuf, word: &str| {
            fs::read_to_string(path).is_ok_and(|s| s.trim() == word)
        };
        dir.flatten().map(|e| e.path()).any(|supply| {
            says(supply.join("type"), "Battery") && says(supply.join("status"), "Discharging")
        })
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    /// No reading without starting a process (macOS's `pmset`): plugged in, the usual pace.
    pub(super) fn on_battery() -> bool {
        false
    }
}
