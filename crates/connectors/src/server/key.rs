//! A key checked when the user gives it (docs/CONNECTORS.md §1.6): one light request to the
//! provider, its model list, which generates nothing and bills nothing (or the path a service
//! names, when its list answers without a key). What the provider says is kept in its own words,
//! the key masked.

use super::Protocol;
use super::list::ask_models;
use crate::ApiConfig;
use crate::classify::{self, Class};

/// What a provider said of a key.
// Clone: the window keeps the answer under its field while the check's task ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyCheck {
    /// The provider took it (a usage or rate limit answered for it too: the key was read).
    Taken,
    /// Refused: unknown, revoked, without the right (401, 403). The provider's words.
    Refused(String),
    /// Taken, out of credit or quota: calls fail until its owner adds some. Its words.
    NoCredit(String),
    /// No answer, or one that says nothing of the key (network, outage, a status no rule
    /// knows): the network's words or the provider's.
    Unsure(String),
}

/// Words a provider answers a bad key with under another status than 401 or 403 (a 400 with
/// `API_KEY_INVALID`, for one).
pub(crate) const BAD_KEY: [&str; 4] = [
    "api_key_invalid",
    "api key not valid",
    "invalid api key",
    "incorrect api key",
];

/// Words of a key that is refused only the model list: a restricted key, which still generates.
const SCOPED: [&str; 2] = ["missing scopes", "insufficient permissions"];

/// Asks the provider at `api` for its models with the key `api` holds, or for `path` under its
/// address when the service names one (its model list answers without a key).
pub async fn check_key(
    api: &ApiConfig,
    protocol: Protocol,
    headers: &[(String, String)],
    path: Option<&str>,
) -> KeyCheck {
    let (status, text) = match ask_models(api, protocol, headers, path).await {
        Ok(answer) => answer,
        Err(why) => return KeyCheck::Unsure(why),
    };
    if (200..300).contains(&status) {
        return KeyCheck::Taken;
    }
    let (class, why) = classify::http(status, None, &text);
    // An error given as a list of errors: the first one's message.
    let why = listed(&text).map_or(why, |m| format!("HTTP {status}: {m}"));
    // The key itself never goes into what is shown, whatever the provider echoed.
    let why = classify::scrub(&classify::mask(&why), api.key.trim());
    let lower = text.to_ascii_lowercase();
    if SCOPED.iter().any(|w| lower.contains(w)) {
        return KeyCheck::Taken;
    }
    if BAD_KEY.iter().any(|w| lower.contains(w)) {
        return KeyCheck::Refused(why);
    }
    match class {
        Class::Auth => KeyCheck::Refused(why),
        Class::Credit => KeyCheck::NoCredit(why),
        // A usage or rate limit answered for this key: the provider read it and knows it.
        Class::Limit => KeyCheck::Taken,
        Class::Busy if status == 429 => KeyCheck::Taken,
        Class::Busy | Class::Down | Class::Reject | Class::Unknown => KeyCheck::Unsure(why),
    }
}

/// The message of the first error of a body that is a list of them.
pub(crate) fn listed(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    // Owned: the message outlives the parsed body.
    v.pointer("/0/error/message")?.as_str().map(str::to_string)
}
