//! The user's own browser, joined when they opened its remote debugging: an installed Chromium
//! then writes `DevToolsActivePort` in its user data folder. Such a browser asks the user's leave
//! for each new connection, so a1pa holds one while it runs and never opens one per call. It
//! drives only the tabs it opens there, behind the user's, and never closes that browser nor a
//! tab it did not open: letting go of it only ends the connection.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::cdp::{Cdp, CdpError};
use super::{Browser, Join, Live, launch};

/// How long the user has to let a1pa in, in their browser's own window, before a1pa's browser
/// serves in its place.
const LEAVE: Duration = Duration::from_secs(30);
/// A port its file names that does not take a connection by then is one nobody listens on.
const REACH: Duration = Duration::from_millis(500);

/// The installed Chromium browsers a1pa can join, by the name the interfaces say.
// Copied: a tag, read by every interface's look at the browser's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Installed {
    Chrome,
    Edge,
    Brave,
    Chromium,
    Vivaldi,
    Opera,
}

impl Installed {
    pub fn name(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Brave => "Brave",
            Self::Chromium => "Chromium",
            Self::Vivaldi => "Vivaldi",
            Self::Opera => "Opera",
        }
    }
}

/// Which browser the shared tabs live in, as the interfaces say it.
// Copied: a few bytes, read at each look of an interface without the browser's lock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Serving {
    /// No browser has served yet in this run: nothing to say.
    #[default]
    Idle,
    /// The user's browser asks them to let a1pa in.
    Asking(Installed),
    /// The user's own browser, with their sign-ins.
    User(Installed),
    /// a1pa's own; with the user's browser that listens but does not serve (it did not let
    /// a1pa in, or the user set it aside), to offer it back.
    Own(Option<Installed>),
}

/// Where an installed browser keeps its user data.
pub struct Root {
    pub browser: Installed,
    pub dir: PathBuf,
}

/// The user data folders of the installed Chromium browsers, preferred first. For a run on the
/// user's own home only: the engine of a throwaway run (a test, a capture) has none.
pub fn roots() -> Vec<Root> {
    let Some(base) = directories::BaseDirs::new() else {
        return Vec::new();
    };
    #[cfg(windows)]
    let list = {
        let local = base.data_local_dir();
        [
            (Installed::Chrome, local.join("Google/Chrome/User Data")),
            (Installed::Edge, local.join("Microsoft/Edge/User Data")),
            (
                Installed::Brave,
                local.join("BraveSoftware/Brave-Browser/User Data"),
            ),
            (Installed::Chromium, local.join("Chromium/User Data")),
            (Installed::Vivaldi, local.join("Vivaldi/User Data")),
            (
                Installed::Opera,
                base.data_dir().join("Opera Software/Opera Stable"),
            ),
        ]
    };
    #[cfg(target_os = "macos")]
    let list = {
        let support = base.home_dir().join("Library/Application Support");
        [
            (Installed::Chrome, support.join("Google/Chrome")),
            (Installed::Chromium, support.join("Chromium")),
            (Installed::Edge, support.join("Microsoft Edge")),
            (
                Installed::Brave,
                support.join("BraveSoftware/Brave-Browser"),
            ),
            (Installed::Vivaldi, support.join("Vivaldi")),
            (Installed::Opera, support.join("com.operasoftware.Opera")),
        ]
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let list = {
        let config = base.config_dir();
        [
            (Installed::Chrome, config.join("google-chrome")),
            (Installed::Chromium, config.join("chromium")),
            (Installed::Edge, config.join("microsoft-edge")),
            (Installed::Brave, config.join("BraveSoftware/Brave-Browser")),
            (Installed::Vivaldi, config.join("vivaldi")),
            (Installed::Opera, config.join("opera")),
        ]
    };
    // Six paths, once a discovery or an engine's start.
    list.into_iter()
        .map(|(browser, dir)| Root { browser, dir })
        .collect()
}

/// A browser of the user's whose remote debugging listens now: which one, its endpoint, and
/// the connection already made to it (no request on it yet: nothing asks the user).
pub(super) struct Exposed {
    pub browser: Installed,
    port: u16,
    path: String,
    stream: tokio::net::TcpStream,
}

/// The first of `roots` whose `DevToolsActivePort` names a port that takes a connection.
pub(super) async fn exposed(roots: &[Root]) -> Option<Exposed> {
    for root in roots {
        // A few bytes, read only when a browser is about to serve.
        let Ok(text) = std::fs::read_to_string(root.dir.join("DevToolsActivePort")) else {
            continue;
        };
        let Some((port, path)) = launch::active_port(&text) else {
            continue;
        };
        let reached =
            tokio::time::timeout(REACH, tokio::net::TcpStream::connect(("127.0.0.1", port))).await;
        if let Ok(Ok(stream)) = reached {
            return Some(Exposed {
                browser: root.browser,
                port,
                path,
                stream,
            });
        }
    }
    None
}

/// Puts back what was said before the user's browser asked, when the wait for its leave is
/// dropped half way (the call that opened a page stopped): no question stays shown that nothing
/// asks any more.
struct Asking<'a> {
    browser: &'a Browser,
    before: Serving,
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        let mut serving = self.browser.serving.lock();
        if matches!(*serving, Serving::Asking(_)) {
            *serving = self.before;
        }
    }
}

impl Browser {
    /// Which browser serves, for the interfaces: never the browser's own lock.
    pub fn serving(&self) -> Serving {
        *self.serving.lock()
    }

    fn say(&self, serving: Serving) {
        *self.serving.lock() = serving;
    }

    /// A capture's scenario: what the interfaces are told serves, no browser joined.
    pub(crate) fn pretend(&self, serving: Serving) {
        self.say(serving);
    }

    fn declined(&self, found: &Exposed) -> bool {
        self.declined
            .lock()
            .as_ref()
            .is_some_and(|(port, path)| *port == found.port && *path == found.path)
    }

    /// The user's browser when it lets a1pa in, the user did not set it aside and `join` allows
    /// it; None: a1pa's own serves, as `serving` says from now on.
    pub(super) async fn join_user(&self, join: Join) -> Option<Arc<Live>> {
        // Taken first: a choice of a1pa's own made from now on ends the wait below.
        let mut aside = self.set_aside.subscribe();
        let wanted = join == Join::Any && self.preferences.read().user_browser();
        let Some(found) = exposed(&self.user).await else {
            self.say(Serving::Own(None));
            return None;
        };
        let browser = found.browser;
        if !wanted || self.declined(&found) {
            self.say(Serving::Own(Some(browser)));
            return None;
        }
        let asking = Asking {
            browser: self,
            before: self.serving(),
        };
        self.say(Serving::Asking(browser));
        let Exposed {
            port, path, stream, ..
        } = found;
        let joined = tokio::select! {
            joined = tokio::time::timeout(LEAVE, Cdp::over(stream, port, &path)) => {
                Some(joined.unwrap_or(Err(CdpError::Timeout)))
            }
            _ = aside.changed() => None,
        };
        // Said below before `asking` goes, which then leaves it as said.
        let _asking = asking;
        match joined {
            Some(Ok(cdp)) => {
                tracing::info!("the shared browser is the user's {}", browser.name());
                self.say(Serving::User(browser));
                // Shared across runtime tasks, as a1pa's own browser's; the connection is
                // shared with each tab's listener.
                Some(Arc::new(Live {
                    process: None,
                    cdp: Arc::new(cdp),
                    leases: AtomicUsize::new(0),
                    released: tokio::sync::Notify::new(),
                    user: Some(browser),
                    generation: self.generation(),
                }))
            }
            joined => {
                if let Some(Err(why)) = &joined {
                    tracing::info!(
                        "the user's {} did not let a1pa in ({why}): a1pa's browser serves",
                        browser.name()
                    );
                }
                // Only the browser's own refusal is remembered; a question left unanswered (its
                // window behind others) or a broken connection is asked again the next time a
                // browser starts serving.
                if let Some(Err(CdpError::Said(_))) = joined {
                    *self.declined.lock() = Some((port, path));
                }
                self.say(Serving::Own(Some(browser)));
                None
            }
        }
    }

    /// The user's choice applied now: the browser serving that is not the one chosen lets go
    /// (a1pa's own ends with its tabs, once an import in flight is done; the user's stays as it
    /// is, every tab with it), and the next page opens in the one chosen. Choosing the user's
    /// asks it again, even after it refused. A recording that cannot be saved keeps the
    /// browser serving, so that nothing recorded is lost.
    pub async fn choose(&self, tabs: &super::answer::Tabs, user: bool) -> Result<(), CdpError> {
        if !user {
            // A wait for the user's leave ends now rather than at its deadline.
            self.set_aside.send_modify(|n| *n = n.wrapping_add(1));
        }
        if user {
            self.declined.lock().take();
        }
        let switching = {
            let state = self.state.lock().await;
            state
                .as_ref()
                .is_some_and(|open| open.live.user.is_some() != user)
        };
        if switching {
            // Shared handles, taken under the list's lock: recordings end without it.
            let open: Vec<_> = tabs.open.lock().iter().map(Arc::clone).collect();
            for tab in open {
                self.finish_recording(&tab).await?;
            }
            let mut state = self.state.lock().await;
            if state
                .as_ref()
                .is_some_and(|open| open.live.user.is_some() != user)
                && let Some(open) = state.take()
            {
                // An import keeps a1pa's own browser until its last cookie is in.
                loop {
                    // Listened to before the count is read, so no release is missed.
                    let released = open.live.released.notified();
                    tokio::pin!(released);
                    released.as_mut().enable();
                    if open.live.leases.load(std::sync::atomic::Ordering::Acquire) == 0 {
                        break;
                    }
                    released.await;
                }
                open.live.finish().await;
            }
        }
        // What will serve the next page, said at once: the choice in force.
        let serving = match (user, self.serving()) {
            (true, Serving::Own(Some(browser))) => Serving::User(browser),
            (false, Serving::User(browser) | Serving::Asking(browser)) => {
                Serving::Own(Some(browser))
            }
            (_, serving) => serving,
        };
        self.say(serving);
        Ok(())
    }

    /// Whether a page opened now would be in the user's browser: it serves, or it would be
    /// joined. An import into a1pa's own profile never writes there.
    pub(super) async fn joins_user(&self) -> bool {
        {
            let state = self.state.lock().await;
            if let Some(open) = state.as_ref().filter(|open| open.live.cdp.is_alive()) {
                return open.live.user.is_some();
            }
        }
        if !self.preferences.read().user_browser() {
            return false;
        }
        exposed(&self.user)
            .await
            .is_some_and(|found| !self.declined(&found))
    }
}
