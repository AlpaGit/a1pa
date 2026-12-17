//! One look for a newer version, straight from the public releases on GitHub (no account, no
//! token, no header that says who asks): the release of this build's line read by the REST API,
//! asked only if it changed since the last look (`If-None-Match`: GitHub counts nothing then, and
//! allows 60 requests an hour without an account); a newer installer downloaded with the
//! release's sums into a folder of its own, checked against its SHA-256 on the disk, then run
//! without a window (`install`), the folder removed whatever happened.

use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use alpaa_connectors::Conditional;

use super::release::{self, LATEST_URL, MAIN_URL, Offer};
use super::version::Version;
use super::{Update, Why};

/// What GitHub's REST API answers in.
const JSON: &str = "application/vnd.github+json";

/// Where releases and their files come from: the web, or a test's fake.
pub(super) trait Source {
    /// A release's answer, unless it is still the one `etag` names.
    fn release(
        &self,
        url: &'static str,
        etag: Option<&str>,
    ) -> impl Future<Output = Result<Conditional, String>> + Send;
    /// A small file (the sums).
    fn bytes(&self, url: &str) -> impl Future<Output = Result<Vec<u8>, String>> + Send;
    /// A file of at most `most` bytes, written to `to` as it comes.
    fn to_file(
        &self,
        url: &str,
        to: &Path,
        most: u64,
    ) -> impl Future<Output = Result<(), String>> + Send;
}

/// The web, as `alpaa_connectors` reaches it.
pub(super) struct Web;

impl Source for Web {
    async fn release(&self, url: &'static str, etag: Option<&str>) -> Result<Conditional, String> {
        alpaa_connectors::get_if_changed(url, JSON, etag).await
    }

    async fn bytes(&self, url: &str) -> Result<Vec<u8>, String> {
        alpaa_connectors::fetch(url).await
    }

    async fn to_file(&self, url: &str, to: &Path, most: u64) -> Result<(), String> {
        use std::io::Write;
        let file = std::fs::File::create(to).map_err(|e| e.to_string())?;
        // Allocated: one buffer for the whole download, so the disk is written in large pieces
        // (each write a moment on the runtime's thread, as a socket read is).
        let mut out = std::io::BufWriter::with_capacity(1 << 20, file);
        let mut got = 0u64;
        alpaa_connectors::fetch_each(url, |chunk, _| {
            got += chunk.len() as u64;
            if got > most {
                // Allocated: the words of a file larger than the release says.
                return Err("larger than the release says".into());
            }
            out.write_all(chunk).map_err(|e| e.to_string())
        })
        .await?;
        out.flush().map_err(|e| e.to_string())
    }
}

/// How a look ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Looked {
    /// The version running is the latest of its line; the tag of the answer that says so, for the
    /// next look.
    Latest(Option<String>),
    /// No release on the line yet, the repository not public yet, or main's release being made
    /// again (it is made again at each push): nothing new now, a look again soon.
    Moving,
    /// A newer version is in place: restarting starts it.
    Installed(String),
}

/// Looks for a newer version than `own`, and puts it in place by `install` (given the installer
/// checked, its exit code back). `etag`: the tag of the last answer that said nothing newer.
/// `declined`: a version put in place here before that did not start (the one before came back):
/// never offered again, a newer one is. `stage`: a folder of its own, emptied first and removed
/// after. `tell` says each step to the interfaces.
pub(super) async fn look<F, Fut>(
    source: &impl Source,
    own: &Version<'_>,
    etag: Option<&str>,
    declined: Option<&str>,
    stage: &Path,
    tell: impl Fn(Update),
    install: F,
) -> Result<Looked, Update>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = io::Result<i32>>,
{
    // A build of main follows main's pre-release; a release the latest release.
    let url = if own.of_main() { MAIN_URL } else { LATEST_URL };
    let (body, etag) = match source.release(url, etag).await {
        Ok(Conditional::NotModified) => return Ok(Looked::Latest(etag.map(str::to_owned))),
        Ok(Conditional::Body { body, etag }) => (body, etag),
        // Not there: no release yet, or not public yet; said as nothing new, in silence.
        Ok(Conditional::Status(404)) => return Ok(Looked::Moving),
        Ok(Conditional::Status(403 | 429)) => return Err(failed(Why::Limited)),
        Ok(Conditional::Status(code)) if code >= 500 => return Err(failed(Why::Down)),
        Ok(Conditional::Status(code)) => return Err(failed(Why::Http(code))),
        Err(words) => return Err(failed(Why::Network(words))),
    };
    let offer = match release::offer(&body, own) {
        Ok(Some(offer)) if Some(offer.version.as_str()) != declined => offer,
        Ok(_) => return Ok(Looked::Latest(etag)),
        // Owned: the words go to the interfaces.
        Err(e) => return Err(failed(Why::Network(e.to_string()))),
    };
    // Owned: the version is said while it comes, and after.
    tell(Update::Fetching {
        version: offer.version.clone(),
    });
    // Owned: the folder goes to the threads that may block.
    let owned = stage.to_path_buf();
    blocking(move || {
        let _ = std::fs::remove_dir_all(&owned);
        std::fs::create_dir_all(&owned)
    })
    .await
    .map_err(system)?;
    let result = fetch_and_install(source, &offer, stage, tell, install).await;
    // Owned: as above.
    let owned = stage.to_path_buf();
    let _ = blocking(move || std::fs::remove_dir_all(owned)).await;
    result.map(|moved| match moved {
        true => Looked::Moving,
        false => Looked::Installed(offer.version),
    })
}

/// Fetches, checks and installs the offer. True: its files were gone meanwhile (main's release
/// made again): nothing was installed.
async fn fetch_and_install<F, Fut>(
    source: &impl Source,
    offer: &Offer,
    stage: &Path,
    tell: impl Fn(Update),
    install: F,
) -> Result<bool, Update>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = io::Result<i32>>,
{
    let gone = |words: &str| words.contains("HTTP 404");
    let sums = match source.bytes(&offer.sums_url).await {
        Ok(sums) => sums,
        Err(words) if gone(&words) => return Ok(true),
        Err(words) => return Err(failed(Why::Network(words))),
    };
    let setup = stage.join(&offer.setup);
    match source.to_file(&offer.setup_url, &setup, offer.size).await {
        Ok(()) => {}
        Err(words) if gone(&words) => return Ok(true),
        Err(words) => return Err(failed(Why::Network(words))),
    }
    // Owned: both go to the thread that reads the installer (tens of megabytes).
    let file = setup.clone();
    let name = offer.setup.clone();
    let checked = blocking(move || {
        let sums = String::from_utf8_lossy(&sums);
        Ok(release::sum_of(&sums, &name).is_some_and(|hex| matches_sum(&file, hex)))
    })
    .await
    .map_err(system)?;
    // Read from the disk right before it runs: only the bytes checked ever run.
    if !checked {
        return Err(failed(Why::Fingerprint));
    }
    // Owned: the version is said while it is put in place.
    tell(Update::Installing {
        version: offer.version.clone(),
    });
    match install(setup).await {
        Ok(0) => Ok(false),
        Ok(code) => Err(failed(Why::Setup(code))),
        Err(e) => Err(system(e)),
    }
}

/// `f` on the threads that may block, never on the engine's own.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| io::Error::other(e.to_string()))?
}

/// Whether the file at `path` has the SHA-256 `hex` (read in blocks, nothing held whole).
fn matches_sum(path: &Path, hex: &str) -> bool {
    use sha2::{Digest, Sha256};
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash).is_ok()
        && crate::own_git::same_digest(&hash.finalize(), &hex.to_ascii_lowercase())
}

fn failed(why: Why) -> Update {
    Update::Failed { why }
}

fn system(e: io::Error) -> Update {
    // Owned: the system's words go to the interfaces.
    failed(Why::System(e.to_string()))
}

/// Runs the installer checked, with no window and no question, into `folder` (the version in
/// use's), and waits for its end: its exit code. The installer puts the version in place as
/// `tools/install.ps1` does (it runs that script): the version before kept, the new one on trial,
/// nothing running ever stopped. a1pa quitting meanwhile leaves it to finish: stopped midway, it
/// would leave its script running alone.
pub(super) async fn run_setup(setup: PathBuf, folder: PathBuf) -> io::Result<i32> {
    // Allocated: the log's path and the two arguments that carry a path, once per install.
    let log = setup.with_extension("log");
    let mut dir = std::ffi::OsString::from("/DIR=");
    dir.push(&folder);
    let mut log_arg = std::ffi::OsString::from("/LOG=");
    log_arg.push(&log);
    let mut cmd = tokio::process::Command::new(&setup);
    cmd.args([
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/SP-",
        "/NOCANCEL",
    ])
    .arg(dir)
    // Its log in the folder removed after, never left in the system's temporary folder.
    .arg(log_arg)
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null());
    let status = tokio::time::timeout(Duration::from_secs(15 * 60), cmd.status())
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the installer took too long"))??;
    if !status.success() {
        // What the installer said, for the log of warnings (the folder goes with it).
        if let Ok(said) = blocking(move || std::fs::read_to_string(log)).await {
            // Collected: the log's last lines, joined into one, once on a failure.
            let lines: Vec<&str> = said.lines().collect();
            let tail = lines[lines.len().saturating_sub(8)..].join(" | ");
            tracing::warn!("update: the installer failed: {tail}");
        }
    }
    Ok(status.code().unwrap_or(1))
}
