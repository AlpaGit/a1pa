//! Windows' Recycle Bin (`SHFileOperationW`, no dependency): whether the Recycle Bin of an
//! entry's drive takes it (turned on, by its settings and by no policy, the entry within its
//! size), and the entry sent there without a window.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

/// `SHFILEOPSTRUCTW`: packed to 1 byte on 32-bit Windows, natural on 64-bit (shellapi.h).
#[cfg_attr(target_pointer_width = "64", repr(C))]
#[cfg_attr(target_pointer_width = "32", repr(C, packed(1)))]
struct FileOp {
    hwnd: *mut c_void,
    func: u32,
    from: *const u16,
    to: *const u16,
    flags: u16,
    aborted: i32,
    mappings: *mut c_void,
    title: *const u16,
}

const FO_DELETE: u32 = 3;
const FOF_SILENT: u16 = 0x0004;
const FOF_NOCONFIRMATION: u16 = 0x0010;
const FOF_ALLOWUNDO: u16 = 0x0040;
const FOF_NOERRORUI: u16 = 0x0400;
/// Should the Recycle Bin refuse it after all, Windows asks rather than delete it for good.
const FOF_WANTNUKEWARNING: u16 = 0x4000;
const DRIVE_FIXED: u32 = 3;
/// The longest path Windows' file operation reads, its NUL included.
pub(super) const MAX_PATH: usize = 260;
/// `HKEY_CURRENT_USER` and `HKEY_LOCAL_MACHINE`: the handles' values, sign-extended as
/// Windows defines them.
const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
const HKEY_LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
const RRF_RT_REG_DWORD: u32 = 0x0000_0018;
/// Where Windows keeps each volume's Recycle Bin settings, and the policy that turns the
/// Recycle Bin off for every drive.
const BITBUCKET: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\";
const POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHFileOperationW(op: *mut FileOp) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetVolumePathNameW(path: *const u16, root: *mut u16, len: u32) -> i32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeNameForVolumeMountPointW(root: *const u16, name: *mut u16, len: u32) -> i32;
    fn GetDiskFreeSpaceExW(
        root: *const u16,
        free_to_caller: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: isize,
        sub: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        len: *mut u32,
    ) -> i32;
}

/// `s` as Windows reads it, ended by a NUL, each `/` a `\` (git writes its paths with `/`,
/// which the shell's file operation does not read): built once per call.
fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    let slash = u16::from(b'/');
    s.encode_wide()
        .map(|c| if c == slash { u16::from(b'\\') } else { c })
        .chain(Some(0))
        .collect()
}

/// The DWORD `value` of `key` (ended by a NUL) under `root`; None when it is not there.
fn dword(root: isize, key: &[u16], value: &str) -> Option<u32> {
    let value = wide(std::ffi::OsStr::new(value));
    let (mut data, mut len) = (0u32, 4u32);
    // SAFETY: `key` and `value` end with a NUL; `data` holds the 4 bytes `len` says, and the
    // type asked is a DWORD; the other pointer is null, which the call accepts.
    let code = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut len,
        )
    };
    (code == 0).then_some(data)
}

/// A refusal of the Recycle Bin's, said in the log once.
pub(super) fn refused(why: &str) -> std::io::Error {
    // Allocated: the log's line, once per refusal.
    std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        format!("the Recycle Bin would not take it ({why})"),
    )
}

/// Whether the Recycle Bin of `path`'s drive takes `bytes` more: a fixed drive, its Recycle
/// Bin turned on, with room for it as its settings say. Anything not known: it does not.
pub(super) fn takes(path: &Path, bytes: u64) -> std::io::Result<()> {
    let path_w = wide(path.as_os_str());
    let mut root = [0u16; 261];
    // SAFETY: `path_w` ends with a NUL; `root` holds the 261 units the call is told.
    if unsafe { GetVolumePathNameW(path_w.as_ptr(), root.as_mut_ptr(), 261) } == 0 {
        return Err(refused("no drive"));
    }
    // SAFETY: `root` was filled with a path ended by a NUL.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return Err(refused("not a fixed drive"));
    }
    let mut name = [0u16; 64];
    // SAFETY: `root` ends with a separator and a NUL, as the call wants; `name` holds the 64
    // units it is told (a volume's name takes 50).
    if unsafe { GetVolumeNameForVolumeMountPointW(root.as_ptr(), name.as_mut_ptr(), 64) } == 0 {
        return Err(refused("no volume"));
    }
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    // Owned: the volume's name, read once per entry.
    let name = String::from_utf16_lossy(&name[..end]);
    let guid = name
        .find('{')
        .and_then(|a| name[a..].find('}').map(|b| &name[a..=a + b]))
        .ok_or_else(|| refused("no volume"))?;
    // A policy that turns the Recycle Bin off for every drive, the user's or the machine's.
    let policies = wide(std::ffi::OsStr::new(POLICIES));
    if [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .any(|root| dword(root, &policies, "NoRecycleFiles").is_some_and(|v| v != 0))
    {
        return Err(refused("turned off by a policy"));
    }
    // Allocated: the volume's settings key, once per entry.
    let key = wide(std::ffi::OsStr::new(&format!("{BITBUCKET}{guid}")));
    if dword(HKEY_CURRENT_USER, &key, "NukeOnDelete") == Some(1) {
        return Err(refused("turned off"));
    }
    // Its size in Mio as set; never set, Windows' own: a twentieth of the volume.
    let most = match dword(HKEY_CURRENT_USER, &key, "MaxCapacity") {
        Some(mib) => u64::from(mib) << 20,
        None => {
            let (mut caller, mut total, mut free) = (0u64, 0u64, 0u64);
            // SAFETY: `root` ends with a NUL; the three counts are whole u64s the call fills.
            if unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut caller, &mut total, &mut free) }
                == 0
            {
                return Err(refused("no capacity"));
            }
            total / 20
        }
    };
    // The entry alone must fit: Windows makes room by letting its oldest items go.
    match bytes <= most {
        true => Ok(()),
        false => Err(refused("too large for it")),
    }
}

/// `path` to the Recycle Bin, without a window.
pub(super) fn recycle(path: &Path) -> std::io::Result<()> {
    // The path, ended by two NULs (a list of one): built once per entry.
    let mut from = wide(path.as_os_str());
    from.push(0);
    let mut op = FileOp {
        hwnd: std::ptr::null_mut(),
        func: FO_DELETE,
        from: from.as_ptr(),
        to: std::ptr::null(),
        flags: FOF_SILENT
            | FOF_NOCONFIRMATION
            | FOF_ALLOWUNDO
            | FOF_NOERRORUI
            | FOF_WANTNUKEWARNING,
        aborted: 0,
        mappings: std::ptr::null_mut(),
        title: std::ptr::null(),
    };
    // SAFETY: `op` is a whole SHFILEOPSTRUCTW laid out as shellapi.h declares it, alive for
    // the call; `from` points into a buffer that outlives the call and ends with two NULs;
    // the other pointers are null, which the function accepts for a deletion.
    let code = unsafe { SHFileOperationW(&mut op) };
    let aborted = op.aborted;
    match (code, aborted) {
        (0, 0) => Ok(()),
        // Aborted, or a file in use: tried again at a later look.
        // Allocated: the log's line, once per failure.
        _ => Err(std::io::Error::other(format!("Recycle Bin code {code:#x}"))),
    }
}
