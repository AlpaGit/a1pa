//! Explicit import into a1pa's own browser profile. Discovery only inspects profile metadata;
//! cookie values and OS secrets are read after a profile has been chosen by the user.

mod crypt;
mod discover;
mod read;
#[cfg(windows)]
mod windows;

use serde::{Deserialize, Serialize};

pub use discover::Profile;

/// Exact counts, without cookie names, values, hostnames or source paths in the host protocol.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ImportReport {
    pub imported: u32,
    pub protected: u32,
    pub partitioned: u32,
    pub rejected: u32,
    pub expired: u32,
}

/// Failures are actionable and never contain source database contents or OS secret errors.
#[derive(Debug, Serialize, Deserialize)]
pub enum ImportError {
    Missing,
    Read,
    Browser,
    Stopped,
    /// The user's own browser serves, with its sign-ins: nothing is written into it.
    UserBrowser,
}

impl ImportError {
    pub fn message(&self) -> &'static str {
        use super::said;
        match self {
            Self::Missing => said::browser_import_missing(),
            Self::Read => said::browser_import_read(),
            Self::Browser => said::browser_import_browser(),
            Self::Stopped => said::browser_unavailable(),
            Self::UserBrowser => said::browser_import_user(),
        }
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ImportError {}

impl crate::Engine {
    /// Metadata only. Run on a worker, as with the host's other synchronous disk queries.
    pub fn browser_profiles(&self) -> Vec<Profile> {
        // A throwaway run (a test, a capture) never reads the user's browsers.
        if !self.inner.paths.real_home() {
            return Vec::new();
        }
        // The wire response owns its small list after the discovery worker returns.
        discover::installed()
            .into_iter()
            .map(|s| s.profile)
            .collect()
    }

    /// The source is resolved again by its opaque identifier; a client cannot supply a path.
    pub fn browser_import_profile(
        &self,
        owner: &str,
        profile: &str,
    ) -> impl Future<Output = Result<ImportReport, ImportError>> + use<> {
        // Shared with the runtime task, which outlives the requesting UI callback.
        let inner = std::sync::Arc::clone(&self.inner);
        // Owned identifiers cross threads; borrowed UI text cannot survive its callback.
        let owner = owner.to_owned();
        let profile = profile.to_owned();
        let (send, receive) = futures::channel::oneshot::channel();
        self.inner.rt.spawn(async move {
            // Copied, as for a new page: whether the user set their own browser aside decides
            // where the cookies would go.
            *inner.browser.preferences.write() = inner.config.read().browser.clone();
            if inner.browser.joins_user().await {
                let _ = send.send(Err(ImportError::UserBrowser));
                return;
            }
            let real = inner.paths.real_home();
            let loaded = tokio::task::spawn_blocking(move || {
                // A throwaway run never reads the user's browsers: no profile is theirs.
                if !real {
                    return Err(ImportError::Missing);
                }
                let source = discover::installed()
                    .into_iter()
                    .find(|s| s.profile.id == profile)
                    .ok_or(ImportError::Missing)?;
                read::load(&source)
            })
            .await;
            let result = match loaded {
                Ok(Ok(loaded)) if !inner.leaving() => {
                    inner
                        .browser
                        .import_cookies(&inner.browser_tabs, &owner, loaded)
                        .await
                }
                Ok(Ok(_)) => Err(ImportError::Stopped),
                Ok(Err(error)) => Err(error),
                Err(_) => Err(ImportError::Stopped),
            };
            let _ = send.send(result);
        });
        async move { receive.await.map_err(|_| ImportError::Stopped)? }
    }
}

impl super::Browser {
    async fn import_cookies(
        &self,
        tabs: &super::answer::Tabs,
        owner: &str,
        mut loaded: read::Loaded,
    ) -> Result<ImportReport, ImportError> {
        if loaded.cookies.is_empty() {
            return Ok(loaded.report);
        }
        // A blank page keeps the normal browser lifetime and ownership rules. The source
        // profile is never launched and another conversation's tabs do not take this one.
        let has_page = tabs.open.lock().iter().any(|tab| tab.owner == owner);
        if !has_page {
            // Only a1pa's own: a browser of the user's that appeared since it was looked at
            // gets no tab, and its cookies stay its own.
            self.open_for_in(tabs, owner, "about:blank", None, super::Join::OwnOnly)
                .await
                .map_err(|_| ImportError::Browser)?;
        }
        // Closing the final page may run concurrently. The lease keeps this exact process and
        // profile available until all cookies are handled, without locking other tab actions.
        let cdp = self.lease().await.map_err(|_| ImportError::Browser)?;
        if cdp.live.user.is_some() {
            // Joined since it was looked at: the user's own cookies are never replaced.
            return Err(ImportError::UserBrowser);
        }
        for cookie in loaded.cookies {
            // One cookie per request isolates malformed rows without losing a whole valid
            // batch. JSON owns the cookie only until CDP sends it.
            let result = cdp
                .call(
                    None,
                    "Storage.setCookies",
                    serde_json::json!({"cookies":[cookie]}),
                )
                .await;
            match result {
                Ok(_) => loaded.report.imported += 1,
                Err(super::CdpError::Said(_)) => loaded.report.rejected += 1,
                Err(_) => return Err(ImportError::Browser),
            }
        }
        Ok(loaded.report)
    }
}

impl ImportReport {
    pub fn message(&self) -> String {
        // A front end owns the status after the response goes away; no cookie data is retained.
        format!(
            "{}: {}. {}: {}. {}: {}. {}: {}. {}: {}.{}",
            super::said::browser_imported(),
            self.imported,
            super::said::browser_import_protected(),
            self.protected,
            super::said::browser_import_partitioned(),
            self.partitioned,
            super::said::browser_import_rejected(),
            self.rejected,
            super::said::browser_import_expired(),
            self.expired,
            if self.protected > 0 {
                super::said::browser_import_sign_in()
            } else {
                ""
            }
        )
    }
}

#[cfg(test)]
mod tests;
