//! Positional file IO, the same on every platform.

use std::fs::File;
use std::io;

#[cfg(unix)]
pub fn read_at(file: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, off)
}

#[cfg(windows)]
pub fn read_at(file: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, off)
}

#[cfg(unix)]
pub fn write_at(file: &File, buf: &[u8], off: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::write_at(file, buf, off)
}

#[cfg(windows)]
pub fn write_at(file: &File, buf: &[u8], off: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_write(file, buf, off)
}

/// A rename in folder `dir` made durable: on Unix, a folder's entries reach the disk with the
/// folder's own flush; on Windows, the rename's metadata goes with the file's.
#[cfg(unix)]
pub fn sync_dir(dir: &std::path::Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(windows)]
pub fn sync_dir(_dir: &std::path::Path) -> io::Result<()> {
    Ok(())
}

/// Up to `buf.len()` bytes from `off`: fewer only at the end of the file.
pub fn read_full_at(file: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        let n = read_at(file, &mut buf[got..], off + got as u64)?;
        if n == 0 {
            break;
        }
        got += n;
    }
    Ok(got)
}

pub fn write_all_at(file: &File, mut buf: &[u8], mut off: u64) -> io::Result<()> {
    while !buf.is_empty() {
        let n = write_at(file, buf, off)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "write_at wrote nothing",
            ));
        }
        buf = &buf[n..];
        off += n as u64;
    }
    Ok(())
}
