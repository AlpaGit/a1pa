//! A diagnostic the user can copy and paste where they ask for help: versions, platform, the
//! connectors' state and the folders in use. Nothing in it can let someone in: no key, no token,
//! no password, and the user's home folder is `~`.

use std::sync::Arc;

use crate::config::ConnectorConfig;
use crate::events::Link;
use crate::providers::seen::{Answer, Seen};
use crate::{Engine, Inner};

impl Engine {
    /// The diagnostic, as text (`app` is the window's version). Each connector's program is
    /// looked at first (`providers::seen`: its answer to `--version`, all at once, two seconds
    /// each at most), then the rest is built on a blocking thread of the engine's runtime, never
    /// the caller's: it reads the disk (the index's size) and goes through every line of the log
    /// ring. The answer comes through the future.
    pub fn diagnostic(&self, app: &str) -> impl Future<Output = String> + Send + 'static {
        // Shared with the task that builds it; the version copied for it (a few bytes).
        let (inner, app) = (Arc::clone(&self.inner), app.to_string());
        let built = self.inner.rt.spawn(async move {
            // Copied out of the settings' lock: the programs answer meanwhile, and the lines are
            // built from this same copy (a connector removed meanwhile is still said).
            let connectors = inner.config.read().connectors.clone();
            let seen = futures::future::join_all(connectors.iter().map(|c| {
                crate::providers::seen::seen_here(&inner, c, crate::providers::seen::COPIED)
            }))
            .await;
            // The PATH said below is the login shell's, once read.
            crate::login_env::ready().await;
            tokio::task::spawn_blocking(move || diagnostic(&inner, &app, &connectors, &seen)).await
        });
        // A build that panicked (its panic is in the log), or an engine that quits meanwhile:
        // said in its place, a line built once.
        async move {
            match built.await {
                Ok(Ok(text)) => text,
                Ok(Err(e)) | Err(e) => {
                    format!("a1pa: the diagnostic could not be built ({e})")
                }
            }
        }
    }
}

/// The diagnostic of `connectors`; `seen`, what each one's program answered, in their order.
fn diagnostic(
    inner: &Inner,
    app: &str,
    connectors: &[ConnectorConfig],
    seen: &[Option<Seen>],
) -> String {
    let home = home();
    let mask = |path: &std::path::Path| masked_path(&path.to_string_lossy(), home.as_deref());
    // What lets someone in, masked in the programs' words and the log alike.
    let secrets = secrets(connectors);
    let links = inner.links.lock().clone();
    let paths = &inner.paths;
    let conversations = inner.convs.lock().list();
    let trashed = conversations.iter().filter(|m| m.trashed.is_some()).count();
    let mut out = String::new();
    let mut line = |s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    line(format!("a1pa {app} (engine {})", env!("CARGO_PKG_VERSION")));
    line(format!(
        "platform: {} {} ({})",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::env::consts::FAMILY
    ));
    line(format!("language: {:?}", crate::lang::current()));
    line(format!("config: {}", mask(&paths.config)));
    line(format!("data: {}", mask(&paths.data)));
    line(format!(
        "conversations: {} ({} in the trash)",
        conversations.len() - trashed,
        trashed
    ));
    line(format!("search index: {} bytes", inner.search.disk_bytes()));
    line(format!("connectors: {}", connectors.len()));
    for (k, c) in connectors.iter().enumerate() {
        let link = match links.get(&c.id).copied().unwrap_or_default() {
            Link::Unknown => "not checked",
            Link::Connected => "connected",
            Link::Disconnected => "disconnected",
            Link::Missing => "not installed",
            Link::Unread => "state unread",
        };
        line(format!("- {}", connector_line(c, link, home.as_deref())));
        if let Some(Some(s)) = seen.get(k) {
            line(format!("  {}", program_line(s, &secrets, home.as_deref())));
        }
    }
    // The PATH the programs were looked for on (`login_env`), once.
    let path = crate::providers::seen::folders(alpaa_connectors::env_var("PATH"));
    line(format!(
        "PATH: {}",
        path.iter()
            .map(|p| masked_path(p, home.as_deref()))
            .collect::<Vec<_>>()
            .join(crate::providers::seen::PATH_SEP)
    ));
    // What this process logged lately (`logs`), without a secret either.
    let recent = crate::logs::recent();
    if !recent.is_empty() {
        line(format!("log ({} lines):", recent.len()));
    }
    for l in &recent {
        line(masked_line(l, &secrets, home.as_deref()));
    }
    out
}

/// What the settings hold that lets someone in: the keys, a server's headers, an agent's or an
/// account's CLI's environment (borrowed from the settings, read once per diagnostic).
fn secrets(connectors: &[ConnectorConfig]) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for c in connectors {
        out.extend(c.key.as_deref());
        if let Some(server) = &c.server {
            out.extend(server.headers.values().map(String::as_str));
        }
        if let Some(agent) = &c.agent {
            out.extend(agent.env.values().map(String::as_str));
        }
        if let Some(cli) = &c.cli {
            out.extend(cli.env.values().map(String::as_str));
        }
    }
    // A short value would hide common words: those are no secret worth the name.
    out.retain(|s| s.len() >= 8);
    out
}

/// A log line without what may let someone in: the secrets of the settings, an address past its
/// host, a word shaped like a key; the home folder as `~`. Built once per line of the
/// diagnostic.
fn masked_line(line: &str, secrets: &[&str], home: Option<&str>) -> String {
    let mut text = line.to_string();
    for secret in secrets {
        text = text.replace(secret, "[secret]");
    }
    // The home as it may be printed: plain, with its backslashes doubled (a path shown with
    // `{:?}`), or with forward slashes. Each form built once per line.
    if let Some(h) = home.filter(|h| !h.is_empty()) {
        for form in [h.replace('\\', "\\\\"), h.replace('\\', "/"), h.to_string()] {
            text = replace_ignoring_case(&text, &form, "~");
        }
    }
    let words: Vec<String> = text
        .split(' ')
        .map(|w| {
            if w.contains("://") {
                masked_url(w)
            } else if keyish(w) {
                "[secret]".to_string()
            } else {
                w.to_string()
            }
        })
        .collect();
    words.join(" ")
}

/// A word shaped like a key or a token: `sk-...`, or a long run of letters and digits mixed.
fn keyish(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    let run = w.len() >= 32
        && w.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && w.bytes().any(|b| b.is_ascii_digit())
        && w.bytes().any(|b| b.is_ascii_alphabetic());
    w.starts_with("sk-") || run
}

/// `text` with every `from` (ASCII case aside) as `to`: a Windows path's case may vary.
fn replace_ignoring_case(text: &str, from: &str, to: &str) -> String {
    // Lowered copies to find it, and the line rebuilt: once per line of the diagnostic.
    let lower = text.to_ascii_lowercase();
    let needle = from.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(k) = lower[at..].find(&needle) {
        out.push_str(&text[at..at + k]);
        out.push_str(to);
        at += k + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

/// One connector, without its secrets: what it is, its state, where it points.
fn connector_line(c: &ConnectorConfig, link: &str, home: Option<&str>) -> String {
    let mut s = format!("{} ({}): {link}", c.kind.label(), c.id);
    if c.key.as_deref().is_some_and(|k| !k.is_empty()) {
        s.push_str(", key set");
    }
    if let Some(url) = &c.base_url {
        s.push_str(&format!(", endpoint {}", masked_url(url)));
    }
    if let Some(dir) = &c.config_dir {
        s.push_str(&format!(
            ", folder {}",
            masked_path(&dir.to_string_lossy(), home)
        ));
    }
    s
}

/// A connector's program as the diagnostic says it: where it is, what it answered to
/// `--version`; or that it was not found. The home as `~`, and no secret, in what the user gave
/// and what the program said alike.
fn program_line(s: &Seen, secrets: &[&str], home: Option<&str>) -> String {
    let Some(at) = &s.at else {
        let looked = match (&s.tried, &s.script) {
            (Some(tried), _) => format!("not found at {}", masked_path(tried, home)),
            (None, Some(script)) => format!(
                "not found, only the npm script {}",
                masked_path(script, home)
            ),
            (None, None) => "not found on the PATH".to_string(),
        };
        let program = masked_line(&s.program, secrets, home);
        return format!("program {program}: {looked}");
    };
    let at = masked_path(at, home);
    let runs = s
        .runs
        .as_deref()
        .map(|p| format!(", starts {}", masked_line(p, secrets, home)))
        .unwrap_or_default();
    match &s.answer {
        Some(Answer::Said(said)) => format!(
            "program {at}{runs}, --version: {}",
            masked_line(said, secrets, home)
        ),
        Some(Answer::Empty) | None => format!("program {at}{runs}, nothing said to --version"),
        Some(Answer::Failed(why)) => format!(
            "program {at}{runs}, does not start: {}",
            masked_line(why, secrets, home)
        ),
        Some(Answer::TimedOut(s)) => format!("program {at}{runs}, no answer within {s} s"),
    }
}

/// The user's home folder, to show as `~`.
fn home() -> Option<String> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .filter(|h| !h.is_empty())
}

/// A path with the home folder as `~` (its name is the user's name).
fn masked_path(path: &str, home: Option<&str>) -> String {
    match home {
        Some(h)
            if path
                .get(..h.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(h)) =>
        {
            format!("~{}", &path[h.len()..])
        }
        _ => path.to_string(),
    }
}

/// An endpoint without what may let someone in: its user and password, its query, its fragment.
fn masked_url(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (host, path) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
    let host = host.rsplit('@').next().unwrap_or(host);
    // Its path may hold a key or an account (`/key/...`): only the host goes out.
    let shown = if path.is_empty() {
        host.to_string()
    } else {
        format!("{host}/…")
    };
    if scheme.is_empty() {
        shown
    } else {
        format!("{scheme}://{shown}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConnectorKind;

    /// Whatever the settings hold, the diagnostic shows no key, no token, no password, and not
    /// the user's name.
    #[test]
    fn a_diagnostic_lets_no_secret_out() {
        let c = ConnectorConfig {
            id: "perso".into(),
            kind: ConnectorKind::AnthropicApi,
            name: "Perso".into(),
            key: Some("sk-ant-api03-SECRET-KEY-123".into()),
            base_url: Some("https://alice:hunter2@proxy.example.com/v1?token=abc123#frag".into()),
            config_dir: Some("C:\\Users\\Alice\\.claude-perso".into()),
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        };
        let text = connector_line(&c, "connected", Some("C:\\Users\\Alice"));
        for secret in [
            "SECRET", "sk-ant", "hunter2", "alice", "abc123", "token", "Alice",
        ] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        assert!(text.contains("Anthropic API"), "{text}");
        assert!(text.contains("key set"));
        assert!(text.contains("https://proxy.example.com/"));
        assert!(!text.contains("/v1"));
        // A path that shares its first bytes with home, through a multibyte letter: no panic.
        assert_eq!(masked_path("C:\\Usérs", Some("C:\\Users")), "C:\\Usérs");
        assert!(text.contains("~\\.claude-perso"));
        assert_eq!(masked_url("localhost:8080"), "localhost:8080");
        assert_eq!(masked_path("/home/bob/x", Some("/home/bob")), "~/x");
    }

    /// A program's line in the diagnostic shows neither the user's name nor a secret, in the
    /// path the user gave as in what the program said.
    #[test]
    fn a_program_line_lets_no_secret_out() {
        let home = Some("C:\\Users\\Alice");
        let missing = Seen {
            program: "C:\\Users\\Alice\\bin\\agent.exe".into(),
            at: None,
            tried: Some("C:\\Users\\Alice\\bin\\agent.exe".into()),
            script: None,
            runs: None,
            answer: None,
            path: Vec::new(),
        };
        let text = program_line(&missing, &[], home);
        assert!(!text.contains("Alice"), "{text}");
        assert!(text.contains("~\\bin\\agent.exe"), "{text}");
        let said = Seen {
            at: Some("C:\\Users\\Alice\\bin\\agent.exe".into()),
            tried: None,
            answer: Some(Answer::Said(
                "Error: key sk-ant-api03-SECRET at C:\\Users\\Alice\\.agent".into(),
            )),
            ..missing
        };
        let text = program_line(&said, &["sk-ant-api03-SECRET"], home);
        for secret in ["Alice", "SECRET", "sk-ant"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }

    /// What was logged goes in the diagnostic without a key, a token, an address's path or the
    /// user's name.
    #[test]
    fn a_log_line_lets_no_secret_out() {
        let line = "2026-11-09 00:00:00 WARN  alpaa_connectors: refused with sk-proj-ABCDEF0123 \
                    at https://bob:pw@api.example.com/v1/key/XYZ?token=1 in C:\\Users\\Alice\\x \
                    bearer 0123456789abcdefghijklmnopqrstuvwxyzAB my-header-value";
        let text = masked_line(line, &["my-header-value"], Some("c:\\users\\alice"));
        for secret in [
            "ABCDEF",
            "sk-proj",
            "bob",
            "pw@",
            "XYZ",
            "token",
            "Alice",
            "0123456789a",
            "my-header",
        ] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        assert!(text.contains("https://api.example.com/"), "{text}");
        assert!(text.contains("~\\x"), "{text}");
        // A path printed with `{:?}` (backslashes doubled), or with forward slashes.
        let debugged = masked_line(
            r#"import: Unreadable("C:\\Users\\Alice\\x.zip") C:/Users/Alice/y"#,
            &[],
            Some("C:\\Users\\Alice"),
        );
        assert!(!debugged.contains("Alice"), "{debugged}");
        assert!(
            text.contains("WARN  alpaa_connectors: refused with"),
            "{text}"
        );
    }

    /// The whole diagnostic of an engine with a connector: no secret either.
    #[test]
    fn the_whole_diagnostic_holds_no_key() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let options = crate::Options {
            paths: crate::config::Paths::in_dir(dir.path()),
            factory: std::sync::Arc::new(|_, _| None),
            pricer: std::sync::Arc::new(|_, _| 0),
            features: Default::default(),
        };
        let (engine, _rx) = Engine::start_on(rt.handle().clone(), options);
        engine.add_connector(ConnectorConfig {
            id: "k".into(),
            kind: ConnectorKind::OpenaiApi,
            name: "Work".into(),
            key: Some("sk-proj-VERYSECRET".into()),
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        });
        let text = rt.block_on(engine.diagnostic("0.1.0"));
        assert!(
            !text.contains("VERYSECRET") && !text.contains("sk-proj"),
            "{text}"
        );
        assert!(
            text.contains("OpenAI API (k): not checked, key set"),
            "{text}"
        );
        assert!(text.starts_with("a1pa 0.1.0"));
        engine.shutdown();
    }
}
