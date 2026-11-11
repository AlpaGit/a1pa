//! The agents that speak the Agent Client Protocol, as their own docs start them (read on
//! 2026-11-08 and 2026-11-09; the protocol's agent list and registry, then each agent's docs).
//! A preset only fills the settings: the user may change any of it, and an agent no preset
//! knows is added by its command line.

/// A known agent.
#[derive(Debug, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub command: &'static str,
    pub args: &'static [&'static str],
    /// How its user signs in, in a console of its own: the program and its arguments, as its
    /// docs say. None: its docs give no sign-in of its own (a setup made beforehand, a key).
    pub login: Option<(&'static str, &'static [&'static str])>,
    /// The registry entry whose program a1pa fetches and runs when the user's own install is not
    /// on this machine (`agents::fetched`); None: the user installs it.
    pub registry: Option<&'static str>,
    /// How a1pa speaks with it; None: the Agent Client Protocol.
    pub protocol: Option<crate::config::AgentProtocol>,
}

/// The presets this system runs: every one, but those whose docs name no Windows build there
/// (the last ones of `ALL`).
pub const PRESETS: &[Preset] = if cfg!(windows) {
    ALL.split_at(ALL.len() - UNIX_ONLY).0
} else {
    ALL
};

/// How many presets at the end of `ALL` run only on macOS and Linux.
const UNIX_ONLY: usize = 1;

const ALL: &[Preset] = &[
    // docs/cli/acp-mode.md (`--experimental-acp` is deprecated); a first run of `gemini` picks
    // how to sign in, and a session fails with "Authentication required" until it has.
    Preset {
        id: "gemini",
        name: "Gemini CLI",
        command: "gemini",
        args: &["--acp"],
        login: Some(("gemini", &[])),
        registry: None,
        protocol: None,
    },
    // docs.github.com, Copilot CLI reference, "ACP server" (stdio by default); `/login` in
    // `copilot`.
    Preset {
        id: "copilot",
        name: "GitHub Copilot",
        command: "copilot",
        args: &["--acp"],
        login: Some(("copilot", &[])),
        registry: None,
        protocol: None,
    },
    // cursor.com/docs/cli/acp: `agent acp`, after `agent login`.
    Preset {
        id: "cursor",
        name: "Cursor",
        command: "agent",
        args: &["acp"],
        login: Some(("agent", &["login"])),
        registry: None,
        protocol: None,
    },
    // kiro.dev/docs/cli/acp: `kiro-cli acp`, after `kiro-cli login`.
    Preset {
        id: "kiro",
        name: "Kiro",
        command: "kiro-cli",
        args: &["acp"],
        login: Some(("kiro-cli", &["login"])),
        registry: None,
        protocol: None,
    },
    // Its integration guide: `qwen --acp`; `/auth` in `qwen`.
    Preset {
        id: "qwen",
        name: "Qwen Code",
        command: "qwen",
        args: &["--acp"],
        login: Some(("qwen", &[])),
        registry: None,
        protocol: None,
    },
    // Its ACP reference: `kimi acp`, after `/login` in `kimi`.
    Preset {
        id: "kimi",
        name: "Kimi Code",
        command: "kimi",
        args: &["acp"],
        login: Some(("kimi", &[])),
        registry: None,
        protocol: None,
    },
    // docs.augmentcode.com: `auggie --acp`, after `auggie auth login`.
    Preset {
        id: "auggie",
        name: "Auggie",
        command: "auggie",
        args: &["--acp"],
        login: Some(("auggie", &["auth", "login"])),
        registry: None,
        protocol: None,
    },
    // Its ACP setup: `vibe-acp`, after `vibe --setup`.
    Preset {
        id: "vibe",
        name: "Mistral Vibe",
        command: "vibe-acp",
        args: &[],
        login: Some(("vibe", &["--setup"])),
        registry: None,
        protocol: None,
    },
    // Its ACP guide: `goose acp`, its provider set up beforehand.
    Preset {
        id: "goose",
        name: "Goose",
        command: "goose",
        args: &["acp"],
        login: None,
        registry: None,
        protocol: None,
    },
    // junie.jetbrains.com, Junie CLI ACP.
    Preset {
        id: "junie",
        name: "Junie",
        command: "junie",
        args: &["--acp", "true"],
        login: None,
        registry: None,
        protocol: None,
    },
    // docs.x.ai/build/cli/reference: `grok agent stdio`, after `grok login`.
    Preset {
        id: "grok",
        name: "Grok Build",
        command: "grok",
        args: &["agent", "stdio"],
        login: Some(("grok", &["login"])),
        registry: None,
        protocol: None,
    },
    // docs.opencode.ai/docs/acp: `opencode acp`, its providers signed in by `opencode auth login`.
    Preset {
        id: "opencode",
        name: "OpenCode",
        command: "opencode",
        args: &["acp"],
        login: Some(("opencode", &["auth", "login"])),
        registry: None,
        protocol: None,
    },
    // opencode.ai/docs/server: `opencode serve`, here or on another machine, its password in
    // `OPENCODE_SERVER_PASSWORD`; its providers signed in there, by `opencode auth login`.
    Preset {
        id: "opencode-server",
        name: "OpenCode HTTP",
        command: "http://127.0.0.1:4096",
        args: &[],
        login: None,
        registry: None,
        protocol: Some(crate::config::AgentProtocol::OpenCode),
    },
    // antigravity.google/docs/cli/acp: `agy acp`, signed in by `agy acp --login` (or a key,
    // `GEMINI_API_KEY`, in its variables).
    Preset {
        id: "antigravity",
        name: "Antigravity",
        command: "agy",
        args: &["acp"],
        login: Some(("agy", &["acp", "--login"])),
        registry: Some("antigravity-acp"),
        protocol: None,
    },
    // dev.meta.ai/docs/muse-code and its SDK's docs: `muse acp` (experimental), after `/login`
    // in `muse`.
    Preset {
        id: "muse",
        name: "Muse Code",
        command: "muse",
        args: &["acp"],
        login: Some(("muse", &[])),
        registry: None,
        protocol: None,
    },
    // github.com/earendil-works/pi, docs/rpc.md: `pi --mode rpc`, its own protocol (it speaks
    // no ACP); its providers signed in by `/login` in `pi`.
    Preset {
        id: "pi",
        name: "Pi",
        command: "pi",
        args: &[],
        login: Some(("pi", &[])),
        registry: None,
        protocol: Some(crate::config::AgentProtocol::Pi),
    },
    // fx.sh/docs/using-fx/cli: `fx acp`, after `fx login`; macOS and Linux only (its
    // installation page), so last (`UNIX_ONLY`).
    Preset {
        id: "fx",
        name: "fx",
        command: "fx",
        args: &["acp"],
        login: Some(("fx", &["login"])),
        registry: None,
        protocol: None,
    },
];

/// A preset by its id, of any system: an agent added elsewhere keeps its login.
pub fn preset(id: &str) -> Option<&'static Preset> {
    ALL.iter().find(|p| p.id == id)
}
