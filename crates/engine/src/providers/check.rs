//! A key checked when the user gives it, by one light request to its provider (its model list,
//! which generates and bills nothing), and an account's CLI installed on the user's gesture, by
//! the command its makers document (docs/CONNECTORS.md §1.6). A scenario's machine calls no
//! provider and installs nothing: it answers as it pretends.

use std::future::Future;
use std::path::PathBuf;
use std::time::Duration;

use alpaa_connectors::{ApiConfig, KeyCheck, Update};

use crate::Engine;
use crate::config::{ConnectorKind, Protocol};

/// A key the user just gave, with where it goes: checked before it is kept.
#[derive(Debug, PartialEq, Eq)]
pub struct KeyGiven {
    pub key: String,
    /// Up to and including the API's version.
    pub base_url: String,
    pub protocol: Protocol,
    /// Headers of the user's own (a server's).
    pub headers: Vec<(String, String)>,
    /// Where the key is checked under `base_url` when the model list answers without one (a
    /// preset's `key_path`). None: the model list.
    pub path: Option<&'static str>,
}

impl KeyGiven {
    /// A key of an API connector, at its provider's own address unless another is given (a
    /// compatible endpoint, a test server). None for a kind that takes no key.
    pub fn of_kind(kind: ConnectorKind, key: String, base_url: Option<String>) -> Option<KeyGiven> {
        let (protocol, own) = match kind {
            ConnectorKind::AnthropicApi => (Protocol::Messages, "https://api.anthropic.com/v1"),
            // OpenAI's model list takes the key as a bearer, as Chat Completions does.
            ConnectorKind::OpenaiApi => (Protocol::Chat, "https://api.openai.com/v1"),
            _ => return None,
        };
        Some(KeyGiven {
            key,
            // Owned: the check outlives the caller's borrow.
            // A blank address is the provider's own, as the connector reads it.
            base_url: base_url
                .filter(|u| !u.trim().is_empty())
                .unwrap_or_else(|| own.to_string()),
            protocol,
            headers: Vec::new(),
            path: None,
        })
    }
}

/// How long a scenario's pretended check takes: long enough to see "Checking" for a moment.
const PRETENDED_CHECK: Duration = Duration::from_millis(600);

/// How long a scenario's pretended install runs before it says it installed nothing: a
/// capture sees it under way.
const PRETENDED_INSTALL: Duration = Duration::from_secs(60);

impl Engine {
    /// Asks the provider whether it takes `given`'s key, on the engine's runtime, never blocking
    /// the caller. A scenario's machine asks no provider: a key with "refused" in it is refused,
    /// "credit" is out of credit, "wait" never answers (a capture of the check under way), any
    /// other is taken.
    pub fn check_key(&self, given: KeyGiven) -> impl Future<Output = KeyCheck> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let pretend = self.inner.pretend.get().is_some();
        self.inner.rt.spawn(async move {
            let checked = if pretend {
                pretended_check(&given.key).await
            } else {
                // Owned: the request's settings, built once for the one request.
                let api = ApiConfig::new(given.key.trim()).with_base_url(&given.base_url);
                plain_words(
                    alpaa_connectors::check_key(&api, given.protocol, &given.headers, given.path)
                        .await,
                )
            };
            let _ = tx.send(checked);
        });
        // A runtime gone before it answered: nothing was asked, nothing is known of the key.
        async move {
            rx.await
                .unwrap_or_else(|_| KeyCheck::Unsure(super::said::engine_gone().to_string()))
        }
    }

    /// Installs the CLI of an account kind by the command its makers document
    /// (`detect::install_command`), ten minutes at most; Err: its last words. The caller looks
    /// for the CLIs again once it ends. A scenario's machine installs nothing.
    pub fn install_cli(
        &self,
        kind: ConnectorKind,
    ) -> impl Future<Output = Result<(), String>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let pretend = self.inner.pretend.get().is_some();
        self.inner.rt.spawn(async move {
            let done = if pretend {
                tokio::time::sleep(PRETENDED_INSTALL).await;
                Err(super::said::scenario_installs_nothing().to_string())
            } else {
                // npm is looked for on the login shell's PATH (a version manager's).
                crate::login_env::ready().await;
                match installer(kind) {
                    Some(update) => alpaa_connectors::manifest::run(&update)
                        .await
                        .map_err(|why| missing_npm(kind, why)),
                    None => Err(super::said::no_installer().to_string()),
                }
            };
            let _ = tx.send(done);
        });
        async move {
            rx.await
                .unwrap_or_else(|_| Err(super::said::engine_gone().to_string()))
        }
    }
}

/// A provider's words about a key, shown as they are but for machine separators, made
/// punctuation (AGENTS.md §4, `words::plain`).
fn plain_words(said: KeyCheck) -> KeyCheck {
    match said {
        KeyCheck::Taken => KeyCheck::Taken,
        KeyCheck::Refused(why) => KeyCheck::Refused(crate::words::plain(&why)),
        KeyCheck::NoCredit(why) => KeyCheck::NoCredit(crate::words::plain(&why)),
        KeyCheck::Unsure(why) => KeyCheck::Unsure(crate::words::plain(&why)),
    }
}

/// An install that found no npm says what brings it (Node.js), not only that a program is
/// missing.
fn missing_npm(kind: ConnectorKind, why: String) -> String {
    // As the system says it: Rust's words on Windows, the OS's elsewhere.
    let lower = why.to_ascii_lowercase();
    let missing = lower.contains("program not found") || lower.contains("no such file");
    match kind {
        ConnectorKind::ChatgptAccount if missing => super::said::npm_missing().to_string(),
        _ => why,
    }
}

/// What a scenario's machine answers for a key, as its text says (`Engine::check_key`).
async fn pretended_check(key: &str) -> KeyCheck {
    let key = key.to_ascii_lowercase();
    if key.contains("wait") {
        return std::future::pending().await;
    }
    tokio::time::sleep(PRETENDED_CHECK).await;
    if key.contains("refused") {
        KeyCheck::Refused("HTTP 401: invalid x-api-key".into())
    } else if key.contains("credit") {
        KeyCheck::NoCredit("HTTP 400: Your credit balance is too low to access the API.".into())
    } else {
        KeyCheck::Taken
    }
}

/// The install of a kind's CLI as a program and its arguments: the documented command, run by
/// the shell it is written for (PowerShell for Claude Code's installer on Windows, `sh`
/// elsewhere), or npm's own install for Codex.
fn installer(kind: ConnectorKind) -> Option<Update> {
    let command = crate::detect::install_command(kind)?;
    // Owned: the update outlives this call (it is run on the engine's runtime); a few words.
    let owned = |words: &[&str]| words.iter().map(|w| w.to_string()).collect();
    Some(match kind {
        ConnectorKind::AnthropicAccount | ConnectorKind::GoogleAccount if cfg!(windows) => Update {
            program: PathBuf::from("powershell"),
            args: owned(&["-NoProfile", "-NonInteractive", "-Command", command]),
        },
        ConnectorKind::AnthropicAccount | ConnectorKind::GoogleAccount => Update {
            program: PathBuf::from("sh"),
            args: owned(&["-c", command]),
        },
        // npm's own command, as documented; its Windows shim is a `.cmd`.
        ConnectorKind::ChatgptAccount => {
            let words: Vec<&str> = command.split_whitespace().collect();
            let (npm, args) = words.split_first()?;
            let program = if cfg!(windows) {
                format!("{npm}.cmd")
            } else {
                npm.to_string()
            };
            Update {
                program: PathBuf::from(program),
                args: owned(args),
            }
        }
        _ => return None,
    })
}
