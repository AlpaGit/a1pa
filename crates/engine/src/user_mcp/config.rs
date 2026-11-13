//! Where the user's MCP servers are set up, read as the user wrote them: the `.mcp.json` of the
//! conversation's folders, Claude Code's user settings (`mcpServers` in `~/.claude.json`),
//! Codex's (`[mcp_servers]` in its `config.toml`), and a1pa's own (`[mcp.<name>]` in its
//! settings file, which also turns a found one off, or on again when Codex has it off). The same
//! name is the first one's, in that order from a1pa's own.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use alpaa_connectors::mcp_client::Spec;
use serde_json::Value;

/// Where a server was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    A1pa,
    /// The `.mcp.json` of this folder.
    Project(PathBuf),
    ClaudeCode,
    Codex,
}

/// A server of the user's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    pub source: Source,
    /// None: its settings say no way to reach it a1pa reads (an old SSE server, a typo).
    pub spec: Option<Spec>,
    /// Turned off (in a1pa's settings, or Codex's `enabled = false`).
    pub off: bool,
    /// How it is reached as a list shows it, from its settings as written (`shown`).
    pub how: String,
}

/// The files read: where Claude Code keeps its `.claude.json` (`CLAUDE_CONFIG_DIR`, else the
/// user's home) and Codex's folder (`CODEX_HOME`, else `~/.codex`).
pub struct Places {
    pub home: Option<PathBuf>,
    pub codex: Option<PathBuf>,
}

impl Places {
    /// This machine's, as the CLIs read them.
    pub fn here() -> Places {
        let home = alpaa_connectors::env_var("CLAUDE_CONFIG_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()));
        let codex = alpaa_connectors::env_var("CODEX_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| directories::BaseDirs::new().map(|b| b.home_dir().join(".codex")));
        Places { home, codex }
    }
}

/// Every server set up for a conversation in `folders`, with a1pa's own settings `own` (its
/// `[mcp]` table), read by `read` (a file's text, None: none).
pub fn found(
    own: &toml::Table,
    folders: &[PathBuf],
    places: &Places,
    read: &dyn Fn(&Path) -> Option<String>,
) -> Vec<Server> {
    found_noting(own, folders, places, read, &mut Vec::new())
}

/// `found`, noting in `bad` each file there that does not read as its form (broken JSON, TOML):
/// a list says so rather than finding nothing.
pub fn found_noting(
    own: &toml::Table,
    folders: &[PathBuf],
    places: &Places,
    read: &dyn Fn(&Path) -> Option<String>,
    bad: &mut Vec<PathBuf>,
) -> Vec<Server> {
    let bad = std::cell::RefCell::new(bad);
    // Owned: the path of a file that does not read, kept for the list.
    let noted = |p: &Path| bad.borrow_mut().push(p.to_path_buf());
    let json =
        |p: &Path| -> Option<Value> { serde_json::from_str(&read(p)?).map_err(|_| noted(p)).ok() };
    let toml_of = |p: &Path| -> Option<toml::Table> { read(p)?.parse().map_err(|_| noted(p)).ok() };
    let mut out: Vec<Server> = Vec::new();
    // The names turned off, or on, in a1pa's settings, whatever they come from.
    let (mut off, mut on): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    for (name, entry) in own {
        let Some(t) = entry.as_table() else {
            continue;
        };
        match t.get("off").and_then(toml::Value::as_bool) {
            Some(true) => off.push(name),
            Some(false) => on.push(name),
            None => {}
        }
        if t.contains_key("command") || t.contains_key("url") {
            let (spec, how) = (from_toml(t, "headers"), shown_toml(t));
            push(&mut out, name, Source::A1pa, spec, how, false);
        }
    }
    for folder in folders {
        let file = folder.join(".mcp.json");
        if let Some(v) = json(&file) {
            for (name, spec, how) in from_json(&v["mcpServers"], Some(folder)) {
                // Copied: the folder names where it was found.
                push(
                    &mut out,
                    &name,
                    Source::Project(folder.clone()),
                    spec,
                    how,
                    false,
                );
            }
        }
    }
    if let Some(home) = &places.home
        && let Some(v) = json(&home.join(".claude.json"))
    {
        // Its local scope first (`claude mcp add`'s default: the folder's own, in the user's
        // file), then the user's; run in the conversation's first folder, as a session there.
        let first = folders.first().map(PathBuf::as_path);
        let projects = v["projects"].as_object();
        for folder in folders {
            let key = same_path(folder);
            let local = projects
                .into_iter()
                .flatten()
                .find(|(k, _)| same_path(Path::new(k.as_str())) == key)
                .map(|(_, p)| &p["mcpServers"]);
            for (name, spec, how) in local
                .map(|l| from_json(l, Some(folder)))
                .unwrap_or_default()
            {
                push(&mut out, &name, Source::ClaudeCode, spec, how, false);
            }
        }
        for (name, spec, how) in from_json(&v["mcpServers"], first) {
            push(&mut out, &name, Source::ClaudeCode, spec, how, false);
        }
    }
    if let Some(codex) = &places.codex
        && let Some(t) = toml_of(&codex.join("config.toml"))
        && let Some(servers) = t.get("mcp_servers").and_then(toml::Value::as_table)
    {
        for (name, entry) in servers {
            let Some(e) = entry.as_table() else {
                continue;
            };
            let disabled = e.get("enabled").and_then(toml::Value::as_bool) == Some(false);
            let (mut spec, how) = (from_toml(e, "http_headers"), shown_toml(e));
            // A token Codex reads from a variable, as a header.
            if let (Some(Spec::Http { headers, .. }), Some(var)) = (
                spec.as_mut(),
                e.get("bearer_token_env_var").and_then(toml::Value::as_str),
            ) && let Some(token) = alpaa_connectors::env_var(var)
            {
                let token = token.to_string_lossy();
                headers.insert("Authorization".into(), format!("Bearer {token}"));
            }
            push(&mut out, name, Source::Codex, spec, how, disabled);
        }
    }
    for s in &mut out {
        s.off = (s.off || off.contains(&s.name.as_str())) && !on.contains(&s.name.as_str());
    }
    out
}

/// Adds a server unless one of its name is there already (the first source wins).
fn push(
    out: &mut Vec<Server>,
    name: &str,
    source: Source,
    spec: Option<Spec>,
    how: String,
    off: bool,
) {
    if out.iter().any(|s| s.name == name) {
        return;
    }
    out.push(Server {
        // Owned: the list outlives the files read.
        name: name.to_string(),
        source,
        spec,
        off,
        how,
    });
}

/// The servers of a `mcpServers` object (Claude Code's form), `${VAR}` and `${VAR:-default}`
/// replaced as Claude Code does; a program run in `folder` when the file is a project's.
fn from_json(servers: &Value, folder: Option<&Path>) -> Vec<(String, Option<Spec>, String)> {
    let Some(map) = servers.as_object() else {
        return Vec::new();
    };
    let strings = |v: &Value| -> BTreeMap<String, String> {
        v.as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), expand(v.as_str()?))))
            .collect()
    };
    map.iter()
        .map(|(name, e)| {
            // No type: an address is HTTP, else a program.
            let kind = e["type"].as_str().unwrap_or(match e.get("url") {
                Some(_) => "http",
                None => "stdio",
            });
            let spec = match (kind, e["command"].as_str(), e["url"].as_str()) {
                ("stdio", Some(command), _) => Some(Spec::Stdio {
                    command: expand(command),
                    args: e["args"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a.as_str().map(expand))
                        .collect(),
                    env: strings(&e["env"]),
                    cwd: folder.map(Path::to_path_buf),
                }),
                ("http" | "streamable-http", _, Some(url)) => Some(Spec::Http {
                    url: expand(url),
                    headers: strings(&e["headers"]),
                }),
                _ => None,
            };
            // Shown as written: a `${VAR}` stays its name, never its value. Borrowed from the
            // file: the arguments as written.
            let args: Vec<&str> = e["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let how = shown(e["command"].as_str(), &args, e["url"].as_str());
            // Owned: the name, kept with its server.
            (name.clone(), spec, how)
        })
        .collect()
}

/// How a server is reached as a list shows it, from its settings as written (a `${VAR}` stays
/// its name): its program and arguments, or its address. Never shown: an address's user,
/// password, query and fragment, in the address or an argument; the value of an argument that
/// names a secret (`--token x`, `--api-key=x`, `API_KEY=x`).
pub(super) fn shown(command: Option<&str>, args: &[&str], url: Option<&str>) -> String {
    if let (None, Some(url)) = (command, url) {
        return address(url);
    }
    // Allocated: the line, once per server listed.
    let mut out = command.unwrap_or_default().to_string();
    let mut hide_next = false;
    for a in args {
        out.push(' ');
        let quoted = a.contains(' ');
        if quoted {
            out.push('"');
        }
        match (hide_next, a.split_once('=')) {
            (true, _) => out.push('\u{2026}'),
            (false, Some((k, _))) if secret(k) => {
                out.push_str(k);
                out.push_str("=\u{2026}");
            }
            (false, _) if a.contains("://") => out.push_str(&address(a)),
            (false, _) => out.push_str(a),
        }
        if quoted {
            out.push('"');
        }
        hide_next = a.starts_with('-') && !a.contains('=') && secret(a);
    }
    out
}

/// Whether a word names a secret.
fn secret(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    [
        "token",
        "key",
        "secret",
        "pass",
        "auth",
        "bearer",
        "credential",
    ]
    .iter()
    .any(|s| word.contains(s))
}

/// An address without its user, password, query and fragment.
fn address(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or(url);
    let Some((scheme, rest)) = url.split_once("://") else {
        // Allocated: the address as shown, once per server listed.
        return url.to_string();
    };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    // Allocated: the address as shown, once per server listed.
    format!("{scheme}://{host}{path}")
}

/// `shown` for a server's table in TOML, as written.
fn shown_toml(t: &toml::Table) -> String {
    // Borrowed from the table: the arguments as written.
    let args: Vec<&str> = t
        .get("args")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect();
    shown(
        t.get("command").and_then(toml::Value::as_str),
        &args,
        t.get("url").and_then(toml::Value::as_str),
    )
}

/// A server's table in TOML (a1pa's and Codex's form): a program, or an address with its headers
/// under `headers_key`.
fn from_toml(t: &toml::Table, headers_key: &str) -> Option<Spec> {
    let strings = |key: &str| -> BTreeMap<String, String> {
        t.get(key)
            .and_then(toml::Value::as_table)
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect()
    };
    if let Some(command) = t.get("command").and_then(toml::Value::as_str) {
        return Some(Spec::Stdio {
            command: command.to_string(),
            args: t
                .get("args")
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(str::to_string))
                .collect(),
            env: strings("env"),
            cwd: t
                .get("cwd")
                .and_then(toml::Value::as_str)
                .map(PathBuf::from),
        });
    }
    let url = t.get("url").and_then(toml::Value::as_str)?;
    Some(Spec::Http {
        url: url.to_string(),
        headers: strings(headers_key),
    })
}

/// A folder as Claude Code may have written it: its separators one way, and on Windows its
/// case one way, without a trailing separator. Allocated: compared once per folder.
fn same_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/');
    match cfg!(windows) {
        true => s.to_lowercase(),
        false => s.to_string(),
    }
}

/// `${VAR}` and `${VAR:-default}` in `s`, as a program a1pa starts sees the variables.
fn expand(s: &str) -> String {
    // Allocated: the text with its variables in place.
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find("${") {
        out.push_str(&rest[..at]);
        let Some(end) = rest[at..].find('}') else {
            out.push_str(&rest[at..]);
            return out;
        };
        let inside = &rest[at + 2..at + end];
        let (name, default) = match inside.split_once(":-") {
            Some((n, d)) => (n, Some(d)),
            None => (inside, None),
        };
        match alpaa_connectors::env_var(name).filter(|v| !v.is_empty()) {
            Some(v) => out.push_str(&v.to_string_lossy()),
            None => out.push_str(default.unwrap_or("")),
        }
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    out
}
