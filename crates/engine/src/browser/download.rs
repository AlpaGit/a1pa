//! A private browser when the machine has none. Official release assets are pinned whole,
//! extracted off the runtime, then published only after the program answers its version.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use sha2::{Digest, Sha256};

use super::cdp::CdpError;
use crate::agents::install::Stage;

pub const VERSION: &str = "157.0.8103.78";
static INSTALLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static NEXT: AtomicU64 = AtomicU64::new(0);

/// Copy: transient byte counters or an extraction phase, read by all three front ends.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Progress {
    Fetching { got: u64, total: u64 },
    Unpacking,
}

#[derive(Default)]
pub(super) struct Installer {
    progress: Mutex<Option<Progress>>,
}

impl Installer {
    pub fn progress(&self) -> Option<Progress> {
        *self.progress.lock()
    }

    pub async fn executable(&self, browser: &Path) -> Result<PathBuf, CdpError> {
        let _installing = INSTALLING.lock().await;
        let package =
            package().ok_or_else(|| CdpError::Said(super::said::browser_platform().into()))?;
        // Owned once per installation attempt: all files stay under the browser's private cache.
        let cache = browser.join("runtime");
        let place = cache.join(VERSION);
        let relative = package.program();
        let program = place.join(&relative);
        // Owned by cleanup work, never the UI or a concurrently running extraction.
        let maintenance = cache.clone();
        tokio::task::spawn_blocking(move || Stage::sweep(&maintenance))
            .await
            .map_err(gone)?;
        if usable(&program).await {
            return Ok(program);
        }
        let stage = cache.join(format!(
            "get-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let stage_guard = Stage::new(stage.clone()).map_err(gone)?;
        struct Clear<'a>(&'a Mutex<Option<Progress>>);
        impl Drop for Clear<'_> {
            fn drop(&mut self) {
                self.0.lock().take();
            }
        }
        let _clear = Clear(&self.progress);
        *self.progress.lock() = Some(Progress::Fetching {
            got: 0,
            total: package.size,
        });
        let archive = stage.join("archive.zip");
        let mut file = std::io::BufWriter::new(std::fs::File::create(&archive).map_err(gone)?);
        let mut hash = Sha256::new();
        let mut got = 0u64;
        // Allocated: an immutable official asset address, once for this installation.
        let url = format!(
            "https://storage.googleapis.com/chrome-for-testing-public/{VERSION}/{}/chrome-headless-shell-{}.zip",
            package.platform, package.platform
        );
        alpaa_connectors::fetch_each(&url, |chunk, _| {
            got += chunk.len() as u64;
            if got > package.size {
                return Err(super::said::browser_package().to_string());
            }
            file.write_all(chunk).map_err(|e| e.to_string())?;
            hash.update(chunk);
            *self.progress.lock() = Some(Progress::Fetching {
                got,
                total: package.size,
            });
            Ok(())
        })
        .await
        .map_err(CdpError::Gone)?;
        file.flush().map_err(gone)?;
        drop(file);
        if got != package.size || !crate::own_git::same_digest(&hash.finalize(), package.sha256) {
            return Err(CdpError::Gone(super::said::browser_package().into()));
        }
        *self.progress.lock() = Some(Progress::Unpacking);
        let unpacked = stage.join("unpacked");
        let (mut stage_guard, unpacked) = tokio::task::spawn_blocking(move || {
            crate::agents::install::unpack(&archive, &unpacked, &relative)?;
            Ok::<_, std::io::Error>((stage_guard, unpacked))
        })
        .await
        .map_err(gone)?
        .map_err(gone)?;
        if !usable(&unpacked.join(package.program())).await {
            return Err(CdpError::Gone(super::said::browser_package().into()));
        }
        // No open browser can use this place: its handle is absent while resolving its program.
        // Owned by the blocking publication, so the runtime never waits on a directory removal.
        let publish = place;
        tokio::task::spawn_blocking(move || {
            if publish.exists() {
                std::fs::remove_dir_all(&publish)?;
            }
            std::fs::rename(unpacked, publish)?;
            stage_guard.clean();
            Ok::<_, std::io::Error>(())
        })
        .await
        .map_err(gone)?
        .map_err(gone)?;
        Ok(program)
    }
}

fn gone(error: impl std::fmt::Display) -> CdpError {
    // Owned: the error survives the operation and reaches the front end's inline state.
    CdpError::Gone(error.to_string())
}

async fn usable(program: &Path) -> bool {
    let mut command = tokio::process::Command::new(program);
    command.arg("--version").kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: even discovery stays invisible.
    tokio::time::timeout(Duration::from_secs(5), command.output())
        .await
        .is_ok_and(|r| {
            r.is_ok_and(|o| {
                o.status.success() && String::from_utf8_lossy(&o.stdout).contains(VERSION)
            })
        })
}

struct Package {
    platform: &'static str,
    size: u64,
    sha256: &'static str,
}

impl Package {
    fn program(&self) -> PathBuf {
        // Owned once per lookup: the executable's path within the official archive.
        PathBuf::from(format!(
            "chrome-headless-shell-{}/chrome-headless-shell{}",
            self.platform,
            if cfg!(windows) { ".exe" } else { "" }
        ))
    }
}

/// SHA-256 measured on the six official assets on 2026-11-16, not a repackaged distribution.
/// https://googlechromelabs.github.io/chrome-for-testing/
fn package() -> Option<Package> {
    let (platform, size, sha256) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64" | "aarch64") => (
            "win64",
            126_047_001,
            "2138c1583d25d6f3abec5269943b2f430207d87a539895aa9e90cc4697ec0e1f",
        ),
        ("windows", "x86") => (
            "win32",
            120_403_126,
            "d9829c59dcc79d9e6e920f8ab841f2a9a055dcf54229d756ac0b42dfec303910",
        ),
        ("macos", "x86_64") => (
            "mac-x64",
            110_132_547,
            "f1a6a9561eaf1f409849538de663695d36d72fbf1ebca4d42e47c7b5f2a157f3",
        ),
        ("macos", "aarch64") => (
            "mac-arm64",
            104_822_985,
            "17bf66d53c1b1104dcb641c5b331cd4ac5d200c778f5feed0934a0b92deaf8d6",
        ),
        ("linux", "x86_64") => (
            "linux64",
            127_965_683,
            "f90329720fb61e5a76da9b6b509b6ad12a484c9c5df0359403e935177c6d153a",
        ),
        ("linux", "aarch64") => (
            "linux-arm64",
            128_047_138,
            "912fbf877e53de34d7b3cca5104f3b95607d41bd35412ccc6cd2a599ff0c0dbf",
        ),
        _ => return None,
    };
    Some(Package {
        platform,
        size,
        sha256,
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// A local official archive exercises the actual extractor, CDP rendering and clean close.
    /// This process and disk measure uses neither the network nor an account.
    #[tokio::test]
    #[ignore = "a local browser package measure, run by hand with A1PA_BROWSER_PACKAGE"]
    async fn private_browser_package_measure() {
        let archive =
            PathBuf::from(std::env::var_os("A1PA_BROWSER_PACKAGE").expect("local archive"));
        let package = package().expect("platform");
        let root = tempfile::tempdir().expect("owned extraction folder");
        let start = std::time::Instant::now();
        crate::agents::install::unpack(&archive, root.path(), &package.program())
            .expect("production extractor");
        let program = root.path().join(package.program());
        assert!(usable(&program).await);
        fn bytes(at: &Path) -> u64 {
            std::fs::read_dir(at)
                .expect("entries")
                .map(|e| {
                    let e = e.expect("entry");
                    if e.file_type().expect("kind").is_dir() {
                        bytes(&e.path())
                    } else {
                        e.metadata().expect("metadata").len()
                    }
                })
                .sum()
        }
        println!(
            "Private browser: archive {} bytes, extracted {} bytes, extraction and version {:?}",
            package.size,
            bytes(root.path()),
            start.elapsed()
        );
        let running = super::super::launch::launch(&program, &root.path().join("profile"))
            .await
            .expect("hidden process");
        let browser = super::super::Browser::new(root.path(), Vec::new());
        browser
            .attach(running.port, &running.path)
            .await
            .expect("CDP");
        let page = browser
            .open("data:text/html,<title>Private browser</title><p>Whole installation</p>")
            .await
            .expect("page");
        let content = browser
            .eval(&page, "document.body.textContent")
            .await
            .expect("text");
        assert_eq!(content.as_str(), Some("Whole installation"));
        let picture = browser.capture(&page).await.expect("rendered PNG");
        assert!(!picture.is_empty());

        use super::super::interface::Command;
        let tabs = super::super::answer::Tabs::default();
        browser.open_for(&tabs, "measure", "data:text/html,<title>Fallback recording</title><h1>Fallback recording</h1><input id=field aria-label=Text><p>60 fps with preview, clicks and keys</p>",None).await.expect("shared recording tab");
        browser.preferences.write().set_frame_rate(60);
        browser
            .preferences
            .write()
            .set_bool("record_clicks", true, false);
        browser
            .preferences
            .write()
            .set_bool("record_keys", true, false);
        browser
            .command(
                &tabs,
                "measure",
                Command::Show {
                    page: 1,
                    viewer: "measure".into(),
                    visible: true,
                },
            )
            .await
            .expect("visible viewer");
        browser
            .command(
                &tabs,
                "measure",
                Command::Record {
                    page: 1,
                    active: true,
                },
            )
            .await
            .expect("native MP4 with overlays");
        let tab = tabs.of("measure", 1).expect("owned tab");
        let at = browser.eval(&tab.page,"(() => {const r=document.getElementById('field').getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2}})()").await.expect("field geometry");
        browser
            .command(
                &tabs,
                "measure",
                Command::Click {
                    page: 1,
                    x: at["x"].as_f64().unwrap(),
                    y: at["y"].as_f64().unwrap(),
                },
            )
            .await
            .expect("click while recording");
        browser
            .command(
                &tabs,
                "measure",
                Command::Text {
                    page: 1,
                    text: "Fallback capture".into(),
                },
            )
            .await
            .expect("text while recording");
        browser
            .command(
                &tabs,
                "measure",
                Command::Key {
                    page: 1,
                    key: "Shift+ArrowLeft".into(),
                },
            )
            .await
            .expect("modified key while recording");
        let value = browser.eval(&tab.page,"({value:field.value,start:field.selectionStart,end:field.selectionEnd,overlay:!!window.__a1paRecordingKeys})").await.expect("actual DOM result");
        assert_eq!(value["value"], "Fallback capture");
        assert_eq!(value["start"], "Fallback capture".len() - 1);
        assert_eq!(value["end"], "Fallback capture".len());
        assert_eq!(value["overlay"], true);
        let serial = tabs.snapshot("measure")[0].picture.serial;
        let preview = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let shown = tabs.snapshot("measure").remove(0);
                if shown.picture.serial > serial {
                    break shown.picture;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("live preview during MP4");
        let jpeg = preview.jpeg.expect("decoded preview JPEG");
        assert!(jpeg.starts_with(&[0xff, 0xd8]));
        browser
            .command(
                &tabs,
                "measure",
                Command::Record {
                    page: 1,
                    active: false,
                },
            )
            .await
            .expect("saved MP4");
        let media: Vec<_> = std::fs::read_dir(root.path().join("files"))
            .expect("recording store")
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(media.len(), 1);
        let mp4 = std::fs::read(&media[0]).expect("MP4 bytes");
        assert_eq!(&mp4[4..8], b"ftyp");
        if let Some(output) = std::env::var_os("A1PA_BROWSER_MEASURE_OUTPUT") {
            let output = PathBuf::from(output);
            std::fs::create_dir_all(&output).expect("explicit artifact folder");
            std::fs::write(output.join("fallback157-preview.jpg"), jpeg.as_slice())
                .expect("preview artifact");
            std::fs::write(output.join("fallback157-recording.mp4"), &mp4).expect("video artifact");
        }
        println!(
            "Private browser: 60 fps MP4 {} bytes, live preview {} bytes, clicks and modified keys accepted, all {:?}",
            mp4.len(),
            jpeg.len(),
            start.elapsed()
        );
        browser
            .command(
                &tabs,
                "measure",
                Command::Act {
                    page: 1,
                    action: "close".into(),
                },
            )
            .await
            .expect("recording tab closed");
        browser.close(&page).await.expect("closed");
        drop(browser);
        drop(running);
        println!(
            "Private browser: actual CDP page read and capture, clean process shutdown, all {:?}",
            start.elapsed()
        );
    }
}
