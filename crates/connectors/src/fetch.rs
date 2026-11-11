//! A file fetched by its address, on the user's own gesture: the image of a page they copied or
//! dragged in (AGENTS.md §3: pasting an image makes an attachment, nothing saved first). And a
//! package a1pa installs for the user, piece by piece (`fetch_each`).

use std::time::Duration;

/// The most a fetch takes in: far beyond any image a page shows. It bounds the memory a wrong
/// address could fill (one that serves a video, an endless stream), not what the user may join:
/// a file on disk is joined by its path, whatever its size.
const MAX: u64 = 1 << 30;

/// The bytes at `url` (http or https), or why they could not be had, in the server's or the
/// network's words.
pub async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let too_big = || format!("larger than {} MB", MAX >> 20);
    // Allocated: the file, grown as it comes (its told length at once when there is one).
    let mut out = Vec::new();
    let whole = fetch_each(url, |chunk, told| {
        if told.is_some_and(|told| told > MAX) || (out.len() + chunk.len()) as u64 > MAX {
            return Err(too_big());
        }
        if out.is_empty() {
            out.reserve(told.unwrap_or(0) as usize);
        }
        out.extend_from_slice(chunk);
        Ok(())
    });
    // An image comes in seconds: past two minutes, the address serves something else.
    tokio::time::timeout(Duration::from_secs(120), whole)
        .await
        .map_err(|_| "took more than two minutes".to_string())??;
    Ok(out)
}

/// The bytes at `url` (http or https), handed to `each` as they come, with the length the
/// server told (None: it told none). `each` stops the fetch with its own words. Nothing is kept
/// here: a large package goes to disk without sitting in memory.
pub async fn fetch_each(
    url: &str,
    mut each: impl FnMut(&[u8], Option<u64>) -> Result<(), String>,
) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("not a web address: {url}"));
    }
    let http = reqwest::Client::builder()
        // Some image servers answer nothing to a request that names no program.
        .user_agent(concat!("a1pa/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        // A pause this long between two pieces is a dead link; a slow one still gets through
        // (a package of tens of megabytes may take minutes).
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(said)?;
    let mut resp = http.get(url).send().await.map_err(said)?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    let told = resp.content_length();
    while let Some(chunk) = resp.chunk().await.map_err(said)? {
        each(&chunk, told)?;
    }
    Ok(())
}

/// A request's failure in the network's words: what failed, then its deepest cause (a refused
/// connection, a name not found), without the address (a redirect's carries hundreds of
/// characters of signature). Allocated: the words the caller shows or keeps.
pub(crate) fn said(e: reqwest::Error) -> String {
    let e = e.without_url();
    let top = e.to_string();
    let mut cause: &dyn std::error::Error = &e;
    while let Some(next) = cause.source() {
        cause = next;
    }
    let root = cause.to_string();
    if root == top || top.contains(&root) {
        top
    } else {
        format!("{top}: {root}")
    }
}
