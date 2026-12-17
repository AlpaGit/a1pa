//! The updater against a fake `gh` and a fake install folder: no network, no real install.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use alpaa_connectors::Conditional;

use super::fetch::{Looked, Source, look};
use super::release::{LATEST_URL, MAIN_URL, offer, sum_of};
use super::version::Version;
use super::{Update, Why};

fn v(s: &str) -> Version<'_> {
    Version::parse(s).unwrap()
}

#[test]
fn each_line_follows_its_own_and_never_the_other() {
    // A build of main: a later build of main only, by its count.
    assert!(v("0.1.0-dev.10").older_than(&v("0.1.0-dev.11")));
    assert!(v("0.1.0-dev.10").older_than(&v("0.0.9-dev.11")));
    assert!(!v("0.1.0-dev.10").older_than(&v("0.1.0-dev.10")));
    assert!(!v("0.1.0-dev.10").older_than(&v("0.2.0")));
    // A release: a later release only.
    assert!(v("1.2.3").older_than(&v("1.10.0")));
    assert!(v("1.2.0-rc.1").older_than(&v("1.2.0")));
    assert!(!v("1.2.0").older_than(&v("1.2.0")));
    assert!(!v("1.2.0").older_than(&v("1.1.9")));
    assert!(!v("1.2.0").older_than(&v("9.0.0-dev.1")));
    for wrong in ["", "1.2", "1.2.3.4", "1.2.x", "1.2.3-", "1.2.3-dev.x"] {
        assert_eq!(Version::parse(wrong), None, "{wrong}");
    }
}

/// GitHub's answer for one release (REST), as far as the updater reads it.
fn view(tag: &str, version: &str, sums: bool) -> String {
    let asset = |name: String| {
        format!(
            r#"{{"name":"{name}","size":13,"browser_download_url":"https://github.com/AlpaGit/a1pa/releases/download/{tag}/{name}"}}"#
        )
    };
    let mut assets = vec![
        asset(format!("a1pa-{version}-linux-x64.tar.xz")),
        asset(format!("a1pa-{version}-windows-x64.zip")),
        asset(format!("a1pa-{version}-windows-x64-setup.exe")),
    ];
    if sums {
        assets.push(asset("SHA256SUMS.txt".into()));
    }
    format!(r#"{{"tag_name":"{tag}","assets":[{}]}}"#, assets.join(","))
}

#[cfg(target_arch = "x86_64")]
#[test]
fn a_release_offers_its_installer_only_when_newer_and_summed() {
    let own = v("0.1.0-dev.10");
    let got = offer(view("dev", "0.1.0-dev.12", true).as_bytes(), &own)
        .unwrap()
        .unwrap();
    let base = "https://github.com/AlpaGit/a1pa/releases/download/dev/";
    assert_eq!(got.version, "0.1.0-dev.12");
    assert_eq!(got.setup, "a1pa-0.1.0-dev.12-windows-x64-setup.exe");
    assert_eq!(got.setup_url, format!("{base}{}", got.setup));
    assert_eq!(got.sums_url, format!("{base}SHA256SUMS.txt"));
    assert_eq!(got.size, 13);
    assert_eq!(
        offer(view("dev", "0.1.0-dev.10", true).as_bytes(), &own).unwrap(),
        None
    );
    assert_eq!(
        offer(view("dev", "0.1.0-dev.12", false).as_bytes(), &own).unwrap(),
        None
    );
    assert_eq!(
        offer(view("v0.2.0", "0.2.0", true).as_bytes(), &own).unwrap(),
        None
    );
    assert!(offer(b"not json", &own).is_err());
}

#[test]
fn the_sums_give_each_file_its_own() {
    let a = "a".repeat(64);
    let b = "B".repeat(64);
    let sums = format!("{a}  one.exe\n{b} *two.zip\nshort  three.exe\n");
    assert_eq!(sum_of(&sums, "one.exe"), Some(a.as_str()));
    assert_eq!(sum_of(&sums, "two.zip"), Some(b.as_str()));
    assert_eq!(sum_of(&sums, "three.exe"), None);
    assert_eq!(sum_of(&sums, "one"), None);
}

/// A fake source: one answer for every release asked, its files by address, and what was asked.
#[derive(Default)]
struct Fake {
    /// A status instead of the answer, or the network's words.
    status: Option<u16>,
    down: Option<&'static str>,
    answer: String,
    files: std::collections::HashMap<String, Vec<u8>>,
    asked: Mutex<Vec<(&'static str, Option<String>)>>,
}

/// The tag of every answer of the fake.
const TAG: &str = "\"e1\"";

impl Source for Fake {
    async fn release(&self, url: &'static str, etag: Option<&str>) -> Result<Conditional, String> {
        self.asked
            .lock()
            .unwrap()
            .push((url, etag.map(str::to_owned)));
        if let Some(words) = self.down {
            return Err(words.into());
        }
        Ok(match (self.status, etag) {
            (Some(code), _) => Conditional::Status(code),
            (None, Some(TAG)) => Conditional::NotModified,
            (None, _) => Conditional::Body {
                body: self.answer.clone().into_bytes(),
                etag: Some(TAG.into()),
            },
        })
    }

    async fn bytes(&self, url: &str) -> Result<Vec<u8>, String> {
        self.files.get(url).cloned().ok_or("HTTP 404".into())
    }

    async fn to_file(&self, url: &str, to: &Path, most: u64) -> Result<(), String> {
        let bytes = self.bytes(url).await?;
        if bytes.len() as u64 > most {
            return Err("larger than the release says".into());
        }
        std::fs::write(to, bytes).map_err(|e| e.to_string())
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A release of main whose installer is `setup` (13 bytes as the answer says), summed as
/// `summed`.
fn main_release(setup: &[u8], summed: &[u8]) -> Fake {
    let base = "https://github.com/AlpaGit/a1pa/releases/download/dev/";
    let name = "a1pa-0.1.0-dev.12-windows-x64-setup.exe";
    let mut files = std::collections::HashMap::new();
    files.insert(format!("{base}{name}"), setup.to_vec());
    files.insert(
        format!("{base}SHA256SUMS.txt"),
        format!("{}  {name}\n", sha256_hex(summed)).into_bytes(),
    );
    Fake {
        answer: view("dev", "0.1.0-dev.12", true),
        files,
        ..Fake::default()
    }
}

/// A newer build of main: downloaded, checked, given to the installer, its folder gone after;
/// the version put in place before that did not start: never offered again; a file that is not
/// the one summed: never installed.
#[cfg(target_arch = "x86_64")]
#[tokio::test]
async fn a_newer_build_is_checked_then_installed_and_a_wrong_one_never() {
    let dir = tempfile::tempdir().unwrap();
    let stage = dir.path().join("stage");
    let told = Mutex::new(Vec::new());
    let given = Mutex::new(None);
    let own = v("0.1.0-dev.10");
    let fake = main_release(b"the installer", b"the installer");
    let got = look(
        &fake,
        &own,
        None,
        None,
        &stage,
        |u| told.lock().unwrap().push(u),
        |file| {
            *given.lock().unwrap() = Some(std::fs::read(&file).unwrap());
            async { Ok(0) }
        },
    )
    .await;
    assert_eq!(got, Ok(Looked::Installed("0.1.0-dev.12".into())));
    assert_eq!(
        given.lock().unwrap().as_deref(),
        Some(&b"the installer"[..])
    );
    assert_eq!(
        *told.lock().unwrap(),
        [
            Update::Fetching {
                version: "0.1.0-dev.12".into()
            },
            Update::Installing {
                version: "0.1.0-dev.12".into()
            }
        ]
    );
    assert!(!stage.exists(), "the download's folder goes");
    assert_eq!(fake.asked.lock().unwrap()[0], (MAIN_URL, None));
    let ran = Mutex::new(false);
    let install = |_| {
        *ran.lock().unwrap() = true;
        async { Ok(0) }
    };
    // The version that did not start: not offered again.
    let got = look(
        &fake,
        &own,
        None,
        Some("0.1.0-dev.12"),
        &stage,
        |_| {},
        install,
    )
    .await;
    assert_eq!(got, Ok(Looked::Latest(Some(TAG.into()))));
    // Another file than the one summed: never given to the installer.
    let wrong = main_release(b"something els", b"the installer");
    let got = look(&wrong, &own, None, None, &stage, |_| {}, install).await;
    assert_eq!(
        got,
        Err(Update::Failed {
            why: Why::Fingerprint
        })
    );
    assert!(!*ran.lock().unwrap());
    assert!(!stage.exists());
}

/// What GitHub answers becomes what the settings say: nothing there (no release yet, a
/// repository not public yet) is nothing new, in silence; its limit, its failures, the network's;
/// and an answer unchanged since the last look is the latest, asked with its tag.
#[tokio::test]
async fn what_github_answers_is_what_the_settings_say() {
    let dir = tempfile::tempdir().unwrap();
    let stage = dir.path().join("stage");
    // An install would end in a failure of its own: none of these comes to it.
    let never = |_: PathBuf| async { Ok::<i32, std::io::Error>(99) };
    let at = |fake: Fake, etag: Option<&'static str>| {
        let stage = stage.clone();
        async move {
            let got = look(&fake, &v("1.0.0"), etag, None, &stage, |_| {}, never).await;
            (got, fake.asked.into_inner().unwrap())
        }
    };
    let status = |code| Fake {
        status: Some(code),
        ..Fake::default()
    };
    assert_eq!(at(status(404), None).await.0, Ok(Looked::Moving));
    let limited = Err(Update::Failed { why: Why::Limited });
    assert_eq!(at(status(403), None).await.0, limited);
    assert_eq!(at(status(429), None).await.0, limited);
    let down = Err(Update::Failed { why: Why::Down });
    assert_eq!(at(status(502), None).await.0, down);
    let odd = Err(Update::Failed {
        why: Why::Http(418),
    });
    assert_eq!(at(status(418), None).await.0, odd);
    let offline = Fake {
        down: Some("error sending request: dns error"),
        ..Fake::default()
    };
    assert_eq!(
        at(offline, None).await.0,
        Err(Update::Failed {
            why: Why::Network("error sending request: dns error".into())
        })
    );
    let latest = || Fake {
        answer: view("v1.0.0", "1.0.0", true),
        ..Fake::default()
    };
    // A release reads the latest release; the tag it got asks the next time.
    let (got, asked) = at(latest(), None).await;
    assert_eq!(got, Ok(Looked::Latest(Some(TAG.into()))));
    assert_eq!(asked, [(LATEST_URL, None)]);
    let (got, asked) = at(latest(), Some(TAG)).await;
    assert_eq!(got, Ok(Looked::Latest(Some(TAG.into()))));
    assert_eq!(asked, [(LATEST_URL, Some(TAG.into()))]);
}

/// Only an install is updated: never a build folder, a copy unzipped somewhere, or a folder
/// `tools/install.ps1` was pointed at (the installer would take the real install's place).
#[test]
fn only_an_install_is_updated() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str, mark: Option<&str>| {
        let folder = dir.path().join(name);
        std::fs::create_dir(&folder).unwrap();
        if let Some(mark) = mark {
            std::fs::create_dir(folder.join(mark)).unwrap();
        }
        super::place_of(&folder.join("a1pa.exe"))
    };
    assert_eq!(at("debug", Some(".fingerprint")), super::Place::Build);
    assert_eq!(at("installed", Some("uninstall")), super::Place::Install);
    assert_eq!(at("by-hand", Some("trial")), super::Place::OwnFolder);
    assert_eq!(at("unzipped", None), super::Place::Portable);
}

/// The program at the path a process started from is another file once an install renamed the
/// running one aside and put a new one there.
#[test]
fn a_new_file_at_the_programs_path_is_seen() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("a1pa.exe");
    std::fs::write(&program, b"old").unwrap();
    let own = std::fs::File::open(&program).unwrap();
    assert!(!super::watch::replaced(&own, &program));
    std::fs::rename(&program, dir.path().join("a1pa.exe.old-1")).unwrap();
    assert!(!super::watch::replaced(&own, &program), "nothing there yet");
    std::fs::write(&program, b"new").unwrap();
    assert!(super::watch::replaced(&own, &program));
}

/// The watch wakes on the install, and says a version is in place once its trial mark is there:
/// not for the program's rename alone.
#[cfg(windows)]
#[test]
fn the_watch_says_it_once_the_version_is_whole() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("a1pa.exe");
    std::fs::write(&program, b"old").unwrap();
    std::fs::create_dir(dir.path().join("trial")).unwrap();
    let own = std::fs::File::open(&program).unwrap();
    let (said, heard) = std::sync::mpsc::channel();
    let (asked, was_asked) = std::sync::mpsc::channel();
    let path = program.clone();
    let mark = dir.path().join("trial").join("a1pa");
    let ready = move || {
        let whole = super::watch::replaced(&own, &path) && mark.is_file();
        let _ = asked.send(whole);
        whole
    };
    let watch = super::watch::follow(dir.path(), Duration::from_millis(20), ready, move || {
        let _ = said.send(());
    })
    .unwrap();
    std::fs::rename(&program, dir.path().join("a1pa.exe.old-1")).unwrap();
    std::fs::write(&program, b"new").unwrap();
    // Asked once the folder was quiet, and not yet whole.
    assert_eq!(
        was_asked.recv_timeout(Duration::from_secs(20)),
        Ok(false),
        "never asked"
    );
    assert!(heard.try_recv().is_err());
    std::fs::write(dir.path().join("trial").join("a1pa"), b"").unwrap();
    assert!(
        heard.recv_timeout(Duration::from_secs(20)).is_ok(),
        "never said"
    );
    // Its thread gone before the folder goes.
    watch.end();
}
