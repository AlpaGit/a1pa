//! Manual OS integration check, with an explicitly supplied disposable fixture. No account,
//! model or existing application is used. Output belongs outside the source tree.

use std::path::Path;
use std::time::{Duration, Instant};

use alpaa_connectors::bench::{self, Command};

struct Fixture(std::process::Child, &'static str);

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Ok(windows) = bench::windows(self.1) {
            for window in windows {
                let _ = bench::act(self.1, &Command::Close { window: window.id });
            }
        }
        // Close is posted to the fixture's loop. Let it release its GUI before the normal
        // Stop path decides which descendants to preserve; this is an explicit manual probe.
        let until = Instant::now() + Duration::from_secs(2);
        while bench::windows(self.1).is_ok_and(|windows| !windows.is_empty())
            && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            bench::windows(self.1).is_ok_and(|windows| windows.is_empty()),
            "The disposable fixture did not close its windows."
        );
        alpaa_connectors::end_guarded_process(self.0.id());
        let _ = self.0.wait();
        alpaa_connectors::release_process(&self.0);
    }
}

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> *mut std::ffi::c_void;
    fn OpenDesktopW(
        name: *const u16,
        flags: u32,
        inherit: i32,
        access: u32,
    ) -> *mut std::ffi::c_void;
    fn CloseDesktop(desktop: *mut std::ffi::c_void) -> i32;
    fn GetUserObjectInformationW(
        object: *mut std::ffi::c_void,
        index: i32,
        data: *mut std::ffi::c_void,
        size: u32,
        needed: *mut u32,
    ) -> i32;
}

#[cfg(windows)]
fn heap() -> std::io::Result<u32> {
    // Owned Win32 string used only in this explicit local measure, not in the product protocol.
    let name: Vec<_> = format!("a1pa-bench-{}", std::process::id())
        .encode_utf16()
        .chain(Some(0))
        .collect();
    // SAFETY: opens our generated private desktop, without switching or inheriting its handle.
    let handle = unsafe { OpenDesktopW(name.as_ptr(), 0, 0, 1) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let (mut size, mut needed) = (0u32, 0u32);
    // SAFETY: UOI_HEAPSIZE writes one ULONG; both outputs are live. Close only our opened handle.
    let ok = unsafe {
        GetUserObjectInformationW(handle, 5, (&mut size as *mut u32).cast(), 4, &mut needed)
    };
    let error = std::io::Error::last_os_error();
    unsafe { CloseDesktop(handle) };
    if ok == 0 { Err(error) } else { Ok(size) }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == bench::ARG)
    {
        std::process::exit(bench::launch());
    }
    bench::serve(std::env::current_exe);
    let mut args = std::env::args_os().skip(1);
    let program = args
        .next()
        .ok_or("Pass a disposable fixture executable and an output PNG.")?;
    let output = args
        .next()
        .ok_or("Pass an output PNG path before the fixture's arguments.")?;
    // Owned arguments are reused for two isolated owners of the same disposable fixture.
    let mut args: Vec<_> = args.collect();
    let parent_exits = args.first().is_some_and(|arg| arg == "--parent-exits");
    if parent_exits {
        args.remove(0);
    }
    #[cfg(windows)]
    // SAFETY: reads the current foreground only, without activating or altering any window.
    let foreground = unsafe { GetForegroundWindow() };
    let start = |owner| -> Result<Fixture, Box<dyn std::error::Error>> {
        let child = bench::prepare(Path::new(&program), owner)?
            .into_std()
            .args(&args)
            .spawn()?;
        alpaa_connectors::guard_process_for(&child, Some(owner));
        Ok(Fixture(child, owner))
    };
    let mut child = start("bench-check")?;
    let mut other = start("bench-check-other")?;
    if parent_exits {
        let deadline = Instant::now() + Duration::from_secs(10);
        while child.0.try_wait()?.is_none() || other.0.try_wait()?.is_none() {
            if Instant::now() >= deadline {
                return Err("Fixture parents did not exit.".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("both_parents_exited=true");
    }
    (|| -> Result<(), Box<dyn std::error::Error>> {
        let deadline = Instant::now() + Duration::from_secs(20);
        let window = loop {
            if let Some(window) = bench::windows("bench-check")?
                .into_iter()
                .find(|w| w.width > 200 && w.height > 150)
            {
                break window;
            }
            if Instant::now() >= deadline {
                return Err("The fixture did not create a bench window.".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let theirs = loop {
            if let Some(other) = bench::windows("bench-check-other")?
                .into_iter()
                .find(|w| w.title == window.title)
            {
                break other;
            }
            if Instant::now() >= deadline {
                return Err("The second owner did not create its same-title window.".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_ne!(window.id, theirs.id);
        assert!(
            !bench::windows("bench-check")?
                .iter()
                .any(|w| w.id == theirs.id)
        );
        assert!(bench::capture("bench-check", theirs.id).is_err());
        assert!(bench::act("bench-check-other", &Command::Close { window: window.id }).is_err());
        println!("same_title_owners_isolated=true");
        #[cfg(windows)]
        println!("one_desktop_heap_kib={}", heap()?);
        // The supplied Win32 fixture has a field at (70,140) and a button at (70,190) in its
        // capture. Call this check only with that known fixture for these input checks.
        bench::act(
            "bench-check",
            &Command::Click {
                window: window.id,
                x: 70,
                y: 140,
            },
        )?;
        bench::act(
            "bench-check",
            &Command::Text {
                window: window.id,
                text: "bench hello".into(),
            },
        )?;
        bench::act(
            "bench-check",
            &Command::Key {
                window: window.id,
                key: "Ctrl+A".into(),
            },
        )?;
        bench::act(
            "bench-check",
            &Command::Text {
                window: window.id,
                text: "replaced".into(),
            },
        )?;
        bench::act(
            "bench-check",
            &Command::Click {
                window: window.id,
                x: 70,
                y: 190,
            },
        )?;
        // Clicks run in the target's own message loop, including handlers opening a modal.
        // This deliberate OS probe lets that queue render before taking its evidence image.
        std::thread::sleep(Duration::from_millis(100));
        let frame = bench::capture("bench-check", window.id)?;
        std::fs::write(output, frame.png)?;
        println!(
            "window={} size={}x{} waiting={}",
            window.title, frame.width, frame.height, window.waiting
        );
        #[cfg(windows)]
        // SAFETY: a second read only. The check never switches desktops or sends global input.
        println!(
            "foreground_unchanged={}",
            unsafe { GetForegroundWindow() } == foreground
        );
        // A window from a different conversation cannot be captured or operated on.
        assert!(bench::capture("another-conversation", window.id).is_err());
        assert!(
            bench::act(
                "another-conversation",
                &Command::Close { window: window.id }
            )
            .is_err()
        );
        Ok(())
    })()
}
