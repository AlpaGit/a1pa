//! A development server is proposed only after its own output named a loopback address and
//! that port answered. No blind scan of the user's other projects or network.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// Copied to a front end independently of the scanner's short lock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub url: String,
    pub automatic: bool,
}

#[derive(Default)]
pub(super) struct Previews(Mutex<State>);

#[derive(Default)]
struct State {
    ready: HashMap<String, Vec<Preview>>,
    probing: HashMap<(String, String), bool>,
}

impl crate::Inner {
    pub(crate) fn browser_discover(self: &Arc<Self>, owner: &str, output: &str) {
        for url in addresses(output) {
            self.browser_propose(owner, url, false);
        }
    }

    pub(crate) fn browser_propose(self: &Arc<Self>, owner: &str, url: String, automatic: bool) {
        {
            let mut all = self.browser.previews.0.lock();
            if let Some(preview) = all
                .ready
                .get_mut(owner)
                .and_then(|rows| rows.iter_mut().find(|p| p.url == url))
                && (!automatic || preview.automatic)
            {
                return;
            }
            // The probe owns its identifiers; repeated output shares the in-flight check.
            let key = (owner.to_owned(), url.clone());
            if let Some(wants_open) = all.probing.get_mut(&key) {
                *wants_open |= automatic;
                return;
            }
            all.probing.insert(key, automatic);
        }
        // Owned by the background probe; no output or conversation text is retained.
        let owner = owner.to_owned();
        // Shared until the short TCP probe finishes, never on a window's thread.
        let inner = Arc::clone(self);
        self.rt.spawn(async move {
            if inner.leaving() {
                return;
            }
            let port = loopback_port(&url);
            let up = tokio::time::timeout(std::time::Duration::from_millis(800), async {
                let Some(port) = port else {
                    return automatic
                        && (url.starts_with("https://") || url.starts_with("http://"));
                };
                if tokio::net::TcpStream::connect(("127.0.0.1", port))
                    .await
                    .is_ok()
                {
                    return true;
                }
                tokio::net::TcpStream::connect(("::1", port)).await.is_ok()
            })
            .await;
            let automatic = {
                if inner.leaving() {
                    return;
                }
                let mut all = inner.browser.previews.0.lock();
                // Temporary lookup owns its key outside the scanner's borrowed identifiers.
                let automatic = all
                    .probing
                    .remove(&(owner.clone(), url.clone()))
                    .unwrap_or(automatic);
                if !matches!(up, Ok(true)) {
                    return;
                }
                // The list owns its small identifiers; the probe needs them for automatic open.
                let previews = all.ready.entry(owner.clone()).or_default();
                if let Some(existing) = previews.iter_mut().find(|p| p.url == url) {
                    existing.automatic |= automatic;
                } else {
                    previews.push(Preview {
                        url: url.clone(),
                        automatic,
                    });
                }
                automatic
            };
            if automatic
                && !inner
                    .browser_tabs
                    .snapshot(&owner)
                    .iter()
                    .any(|t| t.url == url)
            {
                *inner.browser.preferences.write() = inner.config.read().browser.clone();
                let _ = inner
                    .browser
                    .command(
                        &inner.browser_tabs,
                        &owner,
                        super::interface::Command::Open { url },
                    )
                    .await;
            }
        });
    }
}

impl crate::Engine {
    pub fn browser_previews(&self, owner: &str) -> Vec<Preview> {
        // A few owned addresses per project; the front end outlives this guard.
        self.inner
            .browser
            .previews
            .0
            .lock()
            .ready
            .get(owner)
            .cloned()
            .unwrap_or_default()
    }
}

/// Candidate addresses come from output, including ANSI color and punctuation around a URL.
pub fn addresses(text: &str) -> Vec<String> {
    // Only candidate URLs are copied, once per chunk; the original output stays elsewhere.
    let mut urls = Vec::new();
    for (at, _) in text.match_indices("http") {
        let part = &text[at..];
        let end = part
            .find(|c: char| {
                c.is_whitespace()
                    || c.is_control()
                    || matches!(c, '\'' | '"' | '<' | '>' | ')' | ']')
            })
            .unwrap_or(part.len());
        let url = part[..end].trim_end_matches([',', ';', '.']);
        if loopback_port(url).is_some() && !urls.iter().any(|u| u == url) {
            urls.push(url.to_owned());
        }
    }
    urls
}

fn loopback_port(url: &str) -> Option<u16> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let (host, port) = authority.rsplit_once(':')?;
    if !matches!(
        host,
        "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]" | "[::]"
    ) {
        return None;
    }
    port.parse().ok().filter(|p| *p != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_local_server_urls_are_proposed_from_command_output() {
        assert_eq!(
            addresses(
                "Local: http://localhost:5173/\nNetwork: http://192.168.1.2:5173/\n\u{1b}[32mhttp://127.0.0.1:8080/demo\u{1b}[0m"
            ),
            ["http://localhost:5173/", "http://127.0.0.1:8080/demo"]
        );
        assert!(
            addresses("https://example.org:443/ http://localhost:0/ http://user@localhost:3000/")
                .is_empty()
        );
    }
}
