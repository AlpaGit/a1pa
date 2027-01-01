//! Process identities retained while the shared application desktop is enumerated.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use super::{
    ENDED, Guard, Handle, IsProcessInJob, Job, PROCESS_IDS, QueryInformationJobObject, WATCH,
    WaitForSingleObject,
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
}

#[repr(C)]
struct Header {
    assigned: u32,
    listed: u32,
}
const HEADER_WORDS: usize = std::mem::size_of::<Header>() / std::mem::size_of::<usize>();

/// Owned process references keep a bench snapshot's identifiers from being recycled while
/// windows are enumerated. The corresponding job membership is checked before insertion.
#[derive(Default)]
pub(crate) struct BenchProcesses {
    held: Vec<(u32, OwnedHandle)>,
}

impl BenchProcesses {
    pub(crate) fn contains(&self, pid: u32) -> bool {
        self.held.iter().any(|(id, _)| *id == pid)
    }

    fn hold(&mut self, pid: u32, job: Handle) -> io::Result<()> {
        if self.contains(pid) {
            return Ok(());
        }
        // SAFETY: Windows validates the snapshot PID; the handle is not inherited and only
        // requests query/synchronization rights, never input or process termination rights.
        let process = unsafe { OpenProcess(WATCH, 0, pid) };
        if process.is_null() {
            let error = io::Error::last_os_error();
            // A descendant may finish between the job query and this attempt to retain it.
            return if error.raw_os_error() == Some(87) {
                Ok(())
            } else {
                Err(error)
            };
        }
        // SAFETY: OpenProcess returned a new owned handle, closed exactly once by OwnedHandle.
        let process = unsafe { OwnedHandle::from_raw_handle(process) };
        let mut inside = 0;
        // SAFETY: both the retained process and the owner's job remain live under Guard's
        // lock. A reused PID is rejected unless its new process belongs to this same job.
        if unsafe { IsProcessInJob(process.as_raw_handle(), job, &mut inside) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the retained process has SYNCHRONIZE access; a zero timeout never waits.
        let state = unsafe { WaitForSingleObject(process.as_raw_handle(), 0) };
        if state == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        if inside != 0 && state != ENDED {
            // One owned reference per live process is necessary through enumeration; a bare
            // PID snapshot could otherwise be recycled into another conversation's window.
            self.held.push((pid, process));
        }
        Ok(())
    }

    /// The processes of a background command's job too (`hold`).
    pub(in crate::platform) fn add(&mut self, job: &Job) -> io::Result<()> {
        // As in `processes_for`, for one job.
        self.retain(job.handle(), &mut vec![0usize; HEADER_WORDS + 32])
    }

    /// The processes in `job` now; `job` is live for the call.
    fn retain(&mut self, job: Handle, buffer: &mut Vec<usize>) -> io::Result<()> {
        loop {
            let bytes =
                u32::try_from(buffer.len() * std::mem::size_of::<usize>()).map_err(|_| {
                    io::Error::other("The application job's process list is too large.")
                })?;
            // SAFETY: the usize buffer is aligned for JOBOBJECT_BASIC_PROCESS_ID_LIST and
            // contains its two u32 fields followed by room for pointer-sized process IDs.
            let ok = unsafe {
                QueryInformationJobObject(
                    job,
                    PROCESS_IDS,
                    buffer.as_mut_ptr().cast(),
                    bytes,
                    std::ptr::null_mut(),
                )
            };
            // SAFETY: the buffer always holds the full header; the OS writes its counts there.
            let header = unsafe { &*buffer.as_ptr().cast::<Header>() };
            let (assigned, listed) = (header.assigned as usize, header.listed as usize);
            let capacity = buffer.len() - HEADER_WORDS;
            if ok == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() == Some(234) && assigned > capacity {
                    // Reuse one buffer across every job in the snapshot. Grow only when the
                    // actual job needs it, rather than silently omitting later descendants.
                    buffer.resize(HEADER_WORDS + assigned, 0);
                    continue;
                }
                return Err(error);
            }
            if listed > capacity {
                return Err(io::Error::other(
                    "Windows returned an invalid application process list.",
                ));
            }
            for &pid in &buffer[HEADER_WORDS..HEADER_WORDS + listed] {
                self.hold(pid as u32, job)?;
            }
            return Ok(());
        }
    }
}

impl Guard {
    pub(in crate::platform) fn processes_for(&self, owner: &str) -> io::Result<BenchProcesses> {
        let mut found = BenchProcesses::default();
        // One reusable aligned query buffer, normally enough for a CLI's few descendants.
        // The retained handles are separate because they must outlive this temporary storage.
        let mut buffer = vec![0usize; HEADER_WORDS + 32];
        for call in self
            .calls
            .iter()
            .filter(|c| c.conversation.as_deref() == Some(owner))
        {
            found.retain(call.job, &mut buffer)?;
        }
        Ok(found)
    }
}
