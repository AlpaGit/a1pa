//! The Agent Client Protocol's official registry (docs/CONNECTORS.md §1.4): every agent it lists,
//! read on the user's gesture only (one request, never at startup), and how each one starts here:
//! by `npx` or `uvx` (its package, fetched by those tools as they run), or as a program for this
//! platform, fetched once into a1pa's data folder, checked against the digest the registry gives
//! and unpacked there (`install`). An agent a preset covers already is left out: its preset runs
//! the user's own install.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::config::{AgentSettings, ConnectorConfig, ConnectorKind};

/// Where the registry's list is.
pub const URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";

/// The registry's ids of the agents a preset covers (`presets`).
const PRESET_IDS: &[&str] = &[
    "gemini",
    "github-copilot-cli",
    "cursor",
    "kiro",
    "qwen-code",
    "kimi-code",
    "auggie",
    "mistral-vibe",
    "goose",
    "junie",
    "grok-build",
    "opencode",
    "antigravity-acp",
];

/// An agent of the registry, as it starts on this platform.
// Clone: the front ends keep the list a read gave while they show it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub version: String,
    /// What it says of itself, in its words.
    pub about: Option<String>,
    pub start: Start,
}

/// How an agent of the registry starts.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Start {
    /// A package run by a tool that fetches it (`npx -y <package>`, `uvx <package>`).
    Package {
        tool: String,
        package: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    /// A program for this platform, in an archive (zip, or tar.gz) checked by its SHA-256.
    Program {
        archive: String,
        sha256: String,
        cmd: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
}

/// This platform as the registry names it.
pub fn platform() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        ("macos", "aarch64") => "darwin-aarch64",
        ("macos", "x86_64") => "darwin-x86_64",
        ("linux", "x86_64") => "linux-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        _ => return None,
    })
}

fn strings(v: &Value) -> Vec<String> {
    // Owned: the list keeps them.
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(str::to_string))
        .collect()
}

fn env(v: &Value) -> Vec<(String, String)> {
    // Owned: the list keeps them.
    v.as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
        .collect()
}

/// The agents of registry list `bytes` that start on platform `on` and that no preset covers, in
/// the registry's order: a package first (nothing to fetch ahead), else this platform's program.
pub fn parse(bytes: &[u8], on: Option<&str>) -> Result<Vec<Listed>, String> {
    // A package only where its tool is on this machine: else this platform's program, which
    // needs none (and a package all the same when there is no program).
    let found = |tool: &str| alpaa_connectors::find_program(tool).is_some();
    parse_with(bytes, on, found)
}

/// `parse`, `has` saying which tools (`npx`, `uvx`) are on this machine.
fn parse_with(
    bytes: &[u8],
    on: Option<&str>,
    has: impl Fn(&str) -> bool,
) -> Result<Vec<Listed>, String> {
    let mut all = every(bytes, on, &|tool| !has(tool))?;
    all.retain(|l| !PRESET_IDS.contains(&l.id.as_str()));
    Ok(all)
}

/// Registry agent `id` as a program for platform `on` when it has one (what a1pa fetches for it,
/// `Engine::install_agent`), a preset's own included. None: the registry has no such agent here.
pub fn find(bytes: &[u8], on: Option<&str>, id: &str) -> Result<Option<Listed>, String> {
    Ok(every(bytes, on, &|_| true)?
        .into_iter()
        .find(|l| l.id == id))
}

/// Every agent of registry list `bytes` that starts on platform `on`, by its package first, or
/// by its program first when `program_first` says so of the package's tool.
fn every(
    bytes: &[u8],
    on: Option<&str>,
    program_first: &dyn Fn(&str) -> bool,
) -> Result<Vec<Listed>, String> {
    let list: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let agents = list["agents"]
        .as_array()
        .ok_or_else(|| "the registry lists no agents".to_string())?;
    // Allocated: the list a read gives (some forty agents, once per gesture).
    let mut out = Vec::new();
    for a in agents {
        let (Some(id), Some(name)) = (a["id"].as_str(), a["name"].as_str()) else {
            continue;
        };
        let d = &a["distribution"];
        let package = ["npx", "uvx"].into_iter().find_map(|tool| {
            let p = &d[tool];
            Some(Start::Package {
                tool: tool.to_string(),
                package: p["package"].as_str()?.to_string(),
                args: strings(&p["args"]),
                env: env(&p["env"]),
            })
        });
        let program = || {
            let b = &d["binary"][on?];
            Some(Start::Program {
                archive: b["archive"].as_str()?.to_string(),
                sha256: b["sha256"].as_str()?.to_ascii_lowercase(),
                cmd: b["cmd"].as_str()?.to_string(),
                args: strings(&b["args"]),
                env: env(&b["env"]),
            })
        };
        let first = matches!(&package, Some(Start::Package { tool, .. }) if program_first(tool));
        let start = match first || package.is_none() {
            true => program().or(package),
            false => package,
        };
        let Some(start) = start else {
            continue;
        };
        out.push(Listed {
            id: id.to_string(),
            name: name.to_string(),
            version: a["version"].as_str().unwrap_or_default().to_string(),
            about: a["description"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string),
            start,
        });
    }
    Ok(out)
}

/// Where a registry agent's program is unpacked: the machine's own data folder (never roamed,
/// as a1pa's own Git), by its id and version, so a newer one sits beside.
pub fn home(data: &Path, l: &Listed) -> PathBuf {
    let root = crate::own_git::place(data).join("agents");
    // Allocated: the folder's name, once per fetch; an agent the registry gives no version of
    // is named by its id alone.
    match l.version.trim() {
        "" => root.join(safe(&l.id)),
        v => root.join(format!("{}-{}", safe(&l.id), safe(v))),
    }
}

/// A name kept to what a folder may hold anywhere.
fn safe(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// How registry agent `l` starts here: its program, arguments and variables; a program where
/// `install` unpacks it under `data`.
pub(crate) fn start_of(l: &Listed, data: &Path) -> (String, Vec<String>, Vec<(String, String)>) {
    // Owned: the settings keep them.
    match &l.start {
        Start::Package {
            tool,
            package,
            args,
            env,
        } => {
            // `npx` asks before it fetches a package: `-y` answers, nobody would see it.
            let mut all = if tool == "npx" {
                vec!["-y".to_string(), package.clone()]
            } else {
                vec![package.clone()]
            };
            all.extend(args.iter().cloned());
            (tool.clone(), all, env.clone())
        }
        Start::Program { cmd, args, env, .. } => {
            let at = super::install::program_in(&home(data, l), cmd);
            (at.display().to_string(), args.clone(), env.clone())
        }
    }
}

/// The connector of registry agent `l`, with an id `taken` says is free, its program unpacked
/// under `data` when it has one (`install` puts it there, and can again: `registry`).
pub fn connector(l: &Listed, data: &Path, taken: impl Fn(&str) -> bool) -> ConnectorConfig {
    let (command, args, env) = start_of(l, data);
    // Allocated: the id, its free form found once at the add.
    let base = format!("acp-{}", safe(&l.id));
    let mut id = base.clone();
    let mut n = 2;
    while taken(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    ConnectorConfig {
        id,
        kind: ConnectorKind::Agent,
        // Owned: the connector keeps its name, and the registry id its program comes from.
        name: l.name.clone(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: Some(AgentSettings {
            command,
            args,
            env: env.into_iter().collect(),
            // A package too: its sign-in goes by the protocol, and "Install" sets it again.
            registry: Some(l.id.clone()),
            ..AgentSettings::default()
        }),
        cli: None,
        own_models: None,
    }
}

/// Where a test serves its registry, on this machine (never the real one).
#[cfg(test)]
static TEST_URL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The registry's list: read on the network, or, on a scenario's machine (`pretended`), from
/// the file `A1PA_REGISTRY` names (none: an empty list).
pub(crate) async fn read_list(pretended: bool) -> Result<Vec<u8>, String> {
    #[cfg(test)]
    if let Some(url) = TEST_URL.lock().ok().and_then(|u| u.clone()) {
        return alpaa_connectors::fetch(&url).await;
    }
    if !pretended {
        return alpaa_connectors::fetch(URL).await;
    }
    match std::env::var_os("A1PA_REGISTRY") {
        Some(file) => std::fs::read(file).map_err(|e| e.to_string()),
        None => Ok(br#"{"agents": []}"#.to_vec()),
    }
}

impl crate::Engine {
    /// The registry's agents for this platform: one request, made on the user's gesture, on the
    /// engine's runtime (a front end awaits it on its own). A scenario's machine calls nothing:
    /// it reads `A1PA_REGISTRY` (a file), else lists none.
    pub fn registry(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<Listed>, String>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let pretended = self.inner.pretend.get().is_some();
        self.inner.rt.spawn(async move {
            let read = read_list(pretended).await;
            // An answer that is no registry list is said in a1pa's words.
            let unreadable = || crate::servers::Unfetched::Registry(None).said();
            let _ = tx.send(read.and_then(|b| parse(&b, platform()).map_err(|_| unreadable())));
        });
        async move {
            rx.await
                .unwrap_or_else(|_| Err(crate::providers::said::engine_gone().to_string()))
        }
    }

    /// Adds registry agent `l`: at once for a package (read as any agent), once its program is
    /// fetched, checked and unpacked otherwise; its card says it is being fetched meanwhile, or
    /// why it could not be, with "Install" to try again.
    pub fn add_from_registry(&self, l: Listed) -> String {
        let data = &self.paths().data;
        let taken = |id: &str| self.inner.config.read().connector(id).is_some();
        let c = connector(&l, data, taken);
        // Owned: the caller keeps the new connector's id (its row stays where it is).
        let id = c.id.clone();
        if matches!(l.start, Start::Package { .. }) {
            self.add_connector(c);
            return id;
        }
        // In the settings straight away, read once its program is there.
        self.set_config(|cfg| cfg.connectors.push(c));
        // Owned: as above, for the fetch.
        super::fetched::fetch(&self.inner, id.clone(), Some(l));
        id
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A test's registry, served on this machine while it lives.
    pub(crate) struct Serving;

    impl Serving {
        pub(crate) fn at(url: String) -> Serving {
            *TEST_URL.lock().unwrap() = Some(url);
            Serving
        }
    }

    impl Drop for Serving {
        fn drop(&mut self) {
            if let Ok(mut url) = TEST_URL.lock() {
                *url = None;
            }
        }
    }

    const LIST: &str = r#"{"version": "1.0.0", "agents": [
        {"id": "gemini", "name": "Gemini CLI", "version": "1", "distribution": {"npx": {"package": "@google/gemini-cli", "args": ["--acp"]}}},
        {"id": "fast-agent", "name": "fast-agent", "version": "0.4", "description": "Agents in Python.",
         "distribution": {"uvx": {"package": "fast-agent-acp", "args": ["serve"], "env": {"A": "1"}}}},
        {"id": "amp-acp", "name": "Amp", "version": "0.12.0", "distribution": {"binary": {
            "windows-x86_64": {"archive": "https://x/amp.zip", "cmd": "amp-acp.exe", "sha256": "AB12"},
            "linux-x86_64": {"archive": "https://x/amp.tar.gz", "cmd": "./amp-acp", "sha256": "cd34", "args": ["--uid="]}}}},
        {"id": "nothing-here", "name": "Elsewhere", "version": "1", "distribution": {"binary": {"darwin-aarch64": {"archive": "u", "cmd": "c", "sha256": "e"}}}}
    ], "extensions": []}"#;

    /// A preset's agent is left out, a package comes first, a program only for this platform;
    /// its digest is read in lowercase, its words kept.
    #[test]
    fn the_registry_is_read_for_this_platform() {
        let list = parse_with(LIST.as_bytes(), Some("windows-x86_64"), |_| true).unwrap();
        let ids: Vec<&str> = list.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["fast-agent", "amp-acp"]);
        assert_eq!(list[0].about.as_deref(), Some("Agents in Python."));
        assert_eq!(
            list[1].start,
            Start::Program {
                archive: "https://x/amp.zip".into(),
                sha256: "ab12".into(),
                cmd: "amp-acp.exe".into(),
                args: Vec::new(),
                env: Vec::new(),
            }
        );
        assert_eq!(
            parse_with(LIST.as_bytes(), None, |_| true).unwrap().len(),
            1
        );
        // Without its tool, a package gives way to this platform's program.
        let both = r#"{"agents": [{"id": "both", "name": "Both", "version": "1", "distribution":
            {"npx": {"package": "both"}, "binary": {"windows-x86_64":
            {"archive": "u", "cmd": "both.exe", "sha256": "ab"}}}}]}"#;
        let with = parse_with(both.as_bytes(), Some("windows-x86_64"), |_| true).unwrap();
        assert!(matches!(with[0].start, Start::Package { .. }));
        let without = parse_with(both.as_bytes(), Some("windows-x86_64"), |_| false).unwrap();
        assert!(matches!(without[0].start, Start::Program { .. }));
        assert!(parse(b"{}", None).is_err());
    }

    /// A package starts by its tool (`npx -y`), a program where it is unpacked; a second one of
    /// the same agent takes the next free id.
    #[test]
    fn an_agent_of_the_registry_becomes_a_connector() {
        let list = parse_with(LIST.as_bytes(), Some("linux-x86_64"), |_| true).unwrap();
        let data = Path::new("/data");
        let uvx = connector(&list[0], data, |_| false);
        let a = uvx.agent.as_ref().unwrap();
        assert_eq!(
            (a.command.as_str(), a.args.as_slice()),
            ("uvx", &["fast-agent-acp".to_string(), "serve".into()][..])
        );
        assert_eq!(a.env["A"], "1");
        let amp = connector(&list[1], data, |id| id == "acp-amp-acp");
        assert_eq!(amp.id, "acp-amp-acp-2");
        let a = amp.agent.as_ref().unwrap();
        assert_eq!(
            PathBuf::from(&a.command),
            Path::new("/data/agents/amp-acp-0.12.0/amp-acp")
        );
        assert_eq!(a.args, ["--uid="]);
    }
}
