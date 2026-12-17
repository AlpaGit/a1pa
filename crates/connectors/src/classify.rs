//! Sorting failures into what can be done about them (AGENTS.md §6, docs/CONNECTORS.md §5.2).
//!
//! An HTTP failure: a retry status, `x-should-retry: true` or a provider at capacity is passing,
//! asked again; a rejected key is `Auth` (the user must act, retrying cannot help); a key's
//! exhausted credit or quota is `Credit` (no window resets it: its owner must add some); a plan's
//! usage limit, however it is worded, is `Limit` (asked again on its own when its window resets);
//! a request the provider rejects for what it is (an unknown model, a refused parameter, a body
//! too large) is `Reject`, never asked again as is; the provider failing (a 5xx) is `Down`; what
//! no rule tells apart (a status of no class, a CLI's words no rule knows) is `Unknown`, asked
//! again as an outage and said as what it is (AGENTS.md §6).

use alpaa_core::{Ask, Stop};

/// How a failed request ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    /// Passing: no connection, a retry status, a stream cut or silent; asked again.
    Busy,
    Down,
    Auth,
    Limit,
    /// A key out of credit or quota: its owner must add some.
    Credit,
    /// The provider rejects this request as it is: sent again unchanged, it fails alike.
    Reject,
    /// Nothing tells what failed: asked again later, as an outage.
    Unknown,
}

/// What a call ends with when its request was rejected for good.
///
/// A call someone waits on (`Ask::foreground`: a turn, a side question, a commit message) fails
/// at once with the provider's reason, which the user can act on (another model, the
/// connector's settings); asked again in a loop it would only fail again. Background calls report an outage.
pub(crate) fn rejected(ask: &Ask) -> Stop {
    if ask.foreground {
        Stop::Fail
    } else {
        Stop::Down
    }
}

/// A class as a call's end; `Busy` there is an outage the engine asks again later.
pub(crate) fn stop(class: Class, ask: &Ask) -> Stop {
    match class {
        Class::Busy | Class::Down => Stop::Down,
        Class::Auth => Stop::Auth,
        Class::Limit => Stop::Limit,
        Class::Credit => Stop::Credit,
        Class::Reject => rejected(ask),
        Class::Unknown => Stop::Unknown,
    }
}

/// A failed HTTP response: its class and why, the provider's message (keys masked).
pub(crate) fn http(status: u16, should_retry: Option<&str>, body: &str) -> (Class, String) {
    let why = format!("HTTP {status}: {}", reason(body));
    let lower = body.to_ascii_lowercase();
    let class = if status == 402 || credit_words(&lower) {
        Class::Credit
    } else if limit_words(&lower) {
        Class::Limit
    } else if status == 401 || status == 403 {
        Class::Auth
    } else if passing(status, should_retry) || capacity_words(&lower) {
        Class::Busy
    } else if (400..500).contains(&status) {
        Class::Reject
    } else if status >= 500 {
        Class::Down
    } else {
        Class::Unknown
    };
    (class, why)
}

/// A retry status, unless `x-should-retry` says otherwise: it decides when it is there.
fn passing(status: u16, should_retry: Option<&str>) -> bool {
    let busy = matches!(status, 408 | 409 | 429) || status >= 500;
    should_retry == Some("true") || (should_retry != Some("false") && busy)
}

/// Why a request failed: the API's message (Anthropic's and OpenAI's errors are
/// `{error: {message}}`), else the start of the body.
pub(crate) fn reason(body: &str) -> String {
    let message = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .and_then(|m| m.as_str())
                .map(str::to_string)
        });
    mask(&message.unwrap_or_else(|| clip(body, 2000)))
}

/// The warning sign agy (Antigravity's CLI) puts before a failure it writes as its reply
/// (`acp::antigravity::failure`).
pub(crate) const AGY_WARNING: char = '\u{26a0}';

/// A key's or a workspace's exhausted credit, quota or spend cap, or a plan without the product,
/// as providers word it: only its owner can act, no window resets it. (Codex's usage limit says
/// "purchase more credits" and "upgrade to Plus" too: those are not here.)
pub(crate) fn credit_words(lower: &str) -> bool {
    // agy's "Your organization's prepaid balance is insufficient" too.
    const WORDS: [&str; 9] = [
        "insufficient_quota",
        "credit balance",
        "prepaid balance",
        "exceeded your current quota",
        "billing_error",
        "out of credits",
        "spend cap",
        "quota exceeded",
        "to use codex with your chatgpt plan",
    ];
    WORDS.iter().any(|w| lower.contains(w))
}

/// A plan's exhausted usage, as providers and their CLIs word it: it lifts when its window
/// resets. "You've hit your usage limit", "You've hit your 5-hour limit, resets 3am", "Weekly
/// limit reached", "You're out of extra usage".
fn limit_words(lower: &str) -> bool {
    // Line by line: a CLI's stderr around the message may say "token" or "context" anywhere.
    lower.lines().any(limit_line)
}

fn limit_line(lower: &str) -> bool {
    // Claude Code's short throttle says it is not one: "Server is temporarily limiting requests
    // (not your usage limit)".
    if lower.contains("not your usage limit") {
        return false;
    }
    // agy's own: "You have exhausted your quota on this model." (a Google plan's window).
    const WORDS: [&str; 4] = [
        "usage limit",
        "usage_limit",
        "out of extra usage",
        "exhausted your quota",
    ];
    if WORDS.iter().any(|w| lower.contains(w)) {
        return true;
    }
    // Not a rate limit: OpenAI words a passing one "Rate limit reached for requests, try again in
    // 20ms". Nor a request too large for the model's context, which no wait lets through.
    const NOT: [&str; 4] = ["rate limit", "rate_limit", "context", "token"];
    const PLAN: [&str; 9] = [
        "hit your",
        "reached your",
        "resets",
        "reset at",
        "will reset",
        "hour limit",
        "weekly limit",
        "daily limit",
        "session limit",
    ];
    lower.contains("limit")
        && !NOT.iter().any(|w| lower.contains(w))
        && PLAN.iter().any(|w| lower.contains(w))
}

/// A provider short of room for now, as providers and their CLIs word it: "Selected model is at
/// capacity", "Overloaded", "The server is busy". Asked again, it goes through once the load
/// drops, whatever status it came with.
fn capacity_words(lower: &str) -> bool {
    const WORDS: [&str; 11] = [
        "at capacity",
        "overloaded",
        "server is busy",
        "server_is_busy",
        "high demand",
        "high load",
        "temporarily unavailable",
        "temporarily limiting",
        "currently unavailable",
        "try again later",
        "slow_down",
    ];
    WORDS.iter().any(|w| lower.contains(w))
}

/// Whether a failure's words say the request was too long for the model's context: the engine
/// then retries with fewer complete messages from the journal.
pub fn too_long(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    TOO_LONG.iter().any(|w| lower.contains(w))
}

/// Whether a read of an account at rest (its plan windows, no model call) failed because its
/// provider refused its session for good: a refresh refused or revoked, a sign-in asked. Its
/// status command may still say signed in (`codex login status` reads only its file), so this
/// is what tells the account must sign in again. An expired access token is not one: the CLI
/// refreshes it itself.
pub fn signed_out(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    SIGNED_OUT.iter().any(|w| lower.contains(w))
}

/// How the CLIs word a session refused for good (Codex 0.177's app server: "Your access token
/// could not be refreshed because your refresh token was revoked. Please log out and sign in
/// again.", seen on 2026-12-12).
const SIGNED_OUT: [&str; 7] = [
    "could not be refreshed",
    "refresh token was revoked",
    "token revoked",
    "sign in again",
    "log in again",
    "not logged in",
    "/login",
];

/// How providers word a request too long for the model's context.
const TOO_LONG: [&str; 5] = [
    "ran out of room in the model",
    "context_length_exceeded",
    "prompt is too long",
    "maximum context length",
    "exceeds the context window",
];

/// What a CLI's error output says, when it says something we can act on: a usage limit, a
/// session the user must renew, a request rejected for good (by its API, or the CLI's own
/// arguments), or an outage (the provider or the network failing). `None`: nothing tells, an
/// unknown failure.
///
/// Only ever given a CLI's error channels (its error results, its error events, its stderr):
/// never the model's own words, which may well talk about logging in.
pub(crate) fn words(text: &str) -> Option<Class> {
    let lower = text.to_ascii_lowercase();
    if credit_words(&lower) {
        return Some(Class::Credit);
    }
    if limit_words(&lower)
        || lower.contains("hit your usage")
        || lower.contains("rate_limit_reached")
    {
        return Some(Class::Limit);
    }
    const AUTH: [&str; 16] = [
        "/login",
        "token revoked",
        "could not resolve authentication method",
        "401 unauthorized",
        "missing bearer",
        "not logged in",
        "log in again",
        "sign in again",
        "authentication_failed",
        "authentication_error",
        "invalid api key",
        "invalid_api_key",
        "oauth token has expired",
        "token_expired",
        "refresh_token",
        "could not be refreshed",
    ];
    if AUTH.iter().any(|w| lower.contains(w)) {
        return Some(Class::Auth);
    }
    // Before the rejections below: Codex words a model at capacity with a 4xx status at times.
    if capacity_words(&lower) {
        return Some(Class::Busy);
    }
    // A CLI refusing its own arguments (a version that dropped a flag we pass, Claude Code
    // refusing full access to root or where a setting forbids it): as Codex's argument parser
    // and Claude Code's word it. Run again, it refuses alike; the turn says why, and another
    // mode runs. A request too large for the model, which no wait lets through either.
    const USAGE: [&str; 9] = [
        "unexpected argument",
        "unknown option",
        "unrecognized option",
        "error: invalid value",
        "cannot be used with root/sudo privileges",
        "disabled by settings",
        "ran out of room in the model",
        "context_length_exceeded",
        "prompt is too long",
    ];
    if USAGE.iter().any(|w| lower.contains(w)) {
        return Some(Class::Reject);
    }
    // Codex words an HTTP failure of its API "unexpected status 404 Not Found: …".
    if lower
        .match_indices("unexpected status ")
        .filter_map(|(at, w)| {
            lower
                .get(at + w.len()..at + w.len() + 3)?
                .parse::<u16>()
                .ok()
        })
        .any(|status| http(status, None, "").0 == Class::Reject)
    {
        return Some(Class::Reject);
    }
    // The provider or the network failing, as APIs, CLIs and their HTTP layers word it: an
    // outage, asked again later. What none of these words say is unknown.
    const DOWN: [&str; 15] = [
        "internal server error",
        "api error: 5",
        "bad gateway",
        "service unavailable",
        "gateway timeout",
        "socket hang up",
        "econnreset",
        "econnrefused",
        "etimedout",
        "eai_again",
        "connection reset",
        "connection refused",
        "timed out",
        "stream disconnected",
        "error sending request",
    ];
    DOWN.iter()
        .any(|w| lower.contains(w))
        .then_some(Class::Down)
}

/// `text` without the connector's own `key`, whatever its shape (a server echoing it back in an
/// error): its first characters only. Allocates only when the key is there.
pub(crate) fn scrub(text: &str, key: &str) -> String {
    let key = key.trim();
    if key.len() < 8 || !text.contains(key) {
        return text.to_string();
    }
    let shown: String = key.chars().take(4).collect();
    text.replace(key, &format!("{shown}…"))
}

/// Keys never reach a log or an error message: whatever looks like one keeps its first
/// characters only.
pub(crate) fn mask(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("sk-") {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let len = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(tail.len());
        if len > 12 {
            out.push_str(&tail[..7]);
            out.push('…');
        } else {
            out.push_str(&tail[..len]);
        }
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

/// The first `max` characters of `text`.
pub(crate) fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => text[..at].to_string(),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request too long for the model, as each provider words it; a rate limit's "token" or a
    /// CLI's "context" is none.
    #[test]
    fn a_request_too_long_for_the_model() {
        assert!(too_long(
            "HTTP 400: prompt is too long: 210000 tokens > 200000 maximum"
        ));
        assert!(too_long(
            "This model's maximum context length is 128000 tokens (context_length_exceeded)"
        ));
        assert!(too_long(
            "Codex ran out of room in the model's context window."
        ));
        assert!(!too_long("Rate limit reached for tokens per min"));
        assert!(!too_long("[debug] context: 3 servers"));
    }

    #[test]
    fn statuses() {
        assert_eq!(
            http(401, None, r#"{"error":{"message":"invalid x-api-key"}}"#),
            (Class::Auth, "HTTP 401: invalid x-api-key".into())
        );
        assert_eq!(http(429, None, "slow down").0, Class::Busy);
        assert_eq!(
            http(
                529,
                None,
                r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#
            )
            .0,
            Class::Busy
        );
        assert_eq!(http(500, Some("false"), "").0, Class::Down);
        assert_eq!(http(400, Some("true"), "").0, Class::Busy);
        // A status of no class (a redirect not followed): nothing tells, said as unknown.
        assert_eq!(http(302, None, "").0, Class::Unknown);
        // Words: an outage when they say one, else nothing tells.
        assert_eq!(
            words("API Error: 500 Internal server error"),
            Some(Class::Down)
        );
        assert_eq!(words("Error: socket hang up"), Some(Class::Down));
        assert_eq!(words("thread 'main' panicked at src/main.rs"), None);
        // A key without credit: no window resets it, only its owner can act.
        assert_eq!(http(429, None, r#"{"error":{"code":"insufficient_quota","message":"You exceeded your current quota"}}"#).0, Class::Credit);
        assert_eq!(http(400, None, r#"{"error":{"message":"Your credit balance is too low to access the Anthropic API."}}"#).0, Class::Credit);
        assert_eq!(http(402, None, "Payment Required").0, Class::Credit);
        assert_eq!(
            words("Error: insufficient_quota: add credit"),
            Some(Class::Credit)
        );
        // A plan's usage limit lifts on its own.
        assert_eq!(
            words("You've hit your usage limit. Try again at 8:30 PM."),
            Some(Class::Limit)
        );
        assert_eq!(http(429, None, r#"{"error":{"message":"Rate limit reached for requests","code":"rate_limit_exceeded"}}"#).0, Class::Busy);
    }

    #[test]
    fn rejected_requests_are_never_outages() {
        for status in [400, 404, 413, 422] {
            assert_eq!(http(status, None, "bad").0, Class::Reject, "{status}");
            assert_eq!(http(status, Some("false"), "bad").0, Class::Reject);
        }
        assert_eq!(
            http(
                404,
                None,
                r#"{"error":{"message":"model: gpt-9 not found"}}"#
            ),
            (Class::Reject, "HTTP 404: model: gpt-9 not found".into())
        );
    }

    #[test]
    fn a_rejection_fails_a_call_someone_waits_on_and_delays_a_background_call() {
        let mut ask = Ask {
            pick: alpaa_core::Pick {
                connector: "c".into(),
                model: "m".into(),
                effort: None,
                speed: None,
            },
            system: "s".into(),
            blocks: Vec::new(),
            imgs: Vec::new(),
            tools: None,
            foreground: false,
        };
        assert_eq!(stop(Class::Reject, &ask), Stop::Down, "a background call");
        assert_eq!(stop(Class::Busy, &ask), Stop::Down);
        assert_eq!(
            stop(Class::Unknown, &ask),
            Stop::Unknown,
            "asked again, said unknown"
        );
        // A side question has no tools either, and the user waits on it.
        ask.foreground = true;
        assert_eq!(stop(Class::Reject, &ask), Stop::Fail, "a side question");
        assert_eq!(stop(Class::Busy, &ask), Stop::Down);
        assert_eq!(stop(Class::Auth, &ask), Stop::Auth);
    }

    #[test]
    fn keys_are_masked() {
        let why = reason(
            r#"{"error":{"message":"Incorrect API key provided: sk-proj-abcdefghijklmnop1234."}}"#,
        );
        assert_eq!(why, "Incorrect API key provided: sk-proj….");
        assert_eq!(mask("no key here, sk-1"), "no key here, sk-1");
    }

    #[test]
    fn cli_words() {
        assert_eq!(
            words("Claude AI usage limit reached|1790000000"),
            Some(Class::Limit)
        );
        assert_eq!(
            words("You've hit your usage limit. Try again at 8:30 PM."),
            Some(Class::Limit)
        );
        assert_eq!(
            words("Invalid API key \u{b7} Please run /login"),
            Some(Class::Auth)
        );
        assert_eq!(
            words("Your access token could not be refreshed"),
            Some(Class::Auth)
        );
        assert_eq!(
            words(
                "unexpected status 401 Unauthorized: Missing bearer or basic authentication in header"
            ),
            Some(Class::Auth)
        );
        assert_eq!(
            words(
                "unexpected status 400 Bad Request: {\"detail\":\"The 'gpt-9' model is not supported\"}"
            ),
            Some(Class::Reject)
        );
        assert_eq!(
            words("unexpected status 503 Service Unavailable"),
            Some(Class::Down)
        );
        assert_eq!(
            words("error: unexpected argument '--ignore-rules' found"),
            Some(Class::Reject)
        );
        assert_eq!(
            words("error: unknown option '--setting-sources'"),
            Some(Class::Reject)
        );
        assert_eq!(
            words(
                "--dangerously-skip-permissions cannot be used with root/sudo privileges for security reasons"
            ),
            Some(Class::Reject),
            "never asked again in a loop"
        );
        assert_eq!(
            words("bypassPermissions mode is disabled by settings"),
            Some(Class::Reject),
            "nor full access a setting forbids"
        );
        assert_eq!(
            words("stream disconnected before completion"),
            Some(Class::Down)
        );
    }

    /// However a plan's limit is worded, it waits for its window: never a failure, never asked
    /// again in a loop.
    #[test]
    fn every_plan_limit_is_a_limit() {
        for said in [
            "You've hit your 5-hour limit \u{b7} resets 3am (Europe/Paris)",
            "You've hit your weekly limit \u{b7} resets Mon 9am",
            "5-hour limit reached \u{2219} resets 6pm",
            "Opus weekly limit reached",
            "Session limit reached",
            "You've reached your Opus limit",
            "Your limit will reset at 3pm (Europe/Paris).",
            "You're out of extra usage \u{b7} resets 3am",
            "Claude AI usage limit reached|1794500000",
            "You've hit your usage limit. Upgrade to Pro, or try again at 8:30 PM.",
            "Error: usage_limit_reached",
        ] {
            assert_eq!(words(said), Some(Class::Limit), "{said}");
            assert_eq!(http(429, None, said).0, Class::Limit, "{said}");
        }
        // Passing, or not a limit at all.
        let rate = "Rate limit reached for gpt-5 on tokens per min. Please try again in 20ms.";
        assert_eq!(http(429, None, rate).0, Class::Busy);
        assert_eq!(
            http(400, None, "prompt is too long: context limit reached").0,
            Class::Reject
        );
    }

    /// The real wordings of Claude Code and Codex (their error references and sources), each
    /// sorted by what can be done about it.
    #[test]
    fn real_wordings() {
        let limit = [
            "You've hit your session limit \u{b7} resets 3:45pm",
            "You've hit your weekly limit \u{b7} resets Mon 12:00am (Europe/Paris)",
            "You've hit your Opus limit \u{b7} resets 3:45pm",
            "You've hit your Sonnet limit \u{b7} resets 3:45pm",
            "You\u{2019}ve hit your usage limit. Visit https://chatgpt.com/codex/settings/usage to purchase more credits or try again at 8:30 PM.",
            "You\u{2019}ve hit your usage limit. Upgrade to Plus to continue using Codex (https://openai.com/chatgpt/pricing), or try again at Nov 9th, 2026 8:30 PM.",
            "You\u{2019}ve hit your usage limit for gpt-6.1-sol. Switch to another model now, or try again at 8:30 PM.",
        ];
        for said in limit {
            assert_eq!(words(said), Some(Class::Limit), "{said}");
        }
        let busy = [
            "API Error: Server is temporarily limiting requests (not your usage limit)",
            "API Error: Request rejected (429) \u{b7} This request would exceed your account's rate limit. Please try again later.",
            "Opus is experiencing high load, please use /model to switch to Sonnet",
        ];
        for said in busy {
            assert_eq!(words(said), Some(Class::Busy), "{said}");
        }
        let credit = [
            "Your workspace is out of credits.",
            "You hit your spend cap for this workspace.",
            "Quota exceeded. Check your plan and billing details.",
            "Your organization's prepaid balance is insufficient. Contact your administrator to add funds.",
            "To use Codex with your ChatGPT plan, upgrade to Plus: https://openai.com/chatgpt/pricing.",
        ];
        for said in credit {
            assert_eq!(words(said), Some(Class::Credit), "{said}");
        }
        assert_eq!(
            words("Codex ran out of room in the model's context window. Start a new thread."),
            Some(Class::Reject)
        );
        assert_eq!(
            words("OAuth token revoked \u{b7} Please run /login"),
            Some(Class::Auth)
        );
        assert_eq!(
            words("Could not resolve authentication method"),
            Some(Class::Auth)
        );
    }

    /// The words around a limit (a CLI's stderr) never hide it.
    #[test]
    fn stderr_around_a_limit_hides_nothing() {
        let said = "You've hit your weekly limit \u{b7} resets Mon 9am\n[debug] refreshing token cache\n[debug] context: 3 servers";
        assert_eq!(words(said), Some(Class::Limit));
    }

    /// A provider at capacity is asked again, whatever status it answers with.
    #[test]
    fn capacity_is_passing() {
        for said in [
            "Selected model is at capacity. Please try a different model.",
            "unexpected status 400 Bad Request: Selected model is at capacity",
            r#"API Error: 529 {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
            "The server is busy. Please try again later.",
            "We're currently experiencing high demand, which may cause temporary errors.",
            "The model is temporarily unavailable",
        ] {
            assert_eq!(words(said), Some(Class::Busy), "{said}");
            assert_eq!(http(400, None, said).0, Class::Busy, "{said}");
        }
        // A rejected key stays the user's to fix, even worded as busy.
        assert_eq!(
            words("Not logged in, please try again later"),
            Some(Class::Auth)
        );
    }
}
