//! Every provider a1pa knows, in the order they are offered: Anthropic and OpenAI (an account or
//! a key), the services online and the servers of this machine (the presets of `servers`), the
//! coding agents (the presets of `agents`), then a server or an agent set up from nothing.

use std::sync::LazyLock;

use super::{Group, ProviderId};
use crate::config::ConnectorKind;

/// A provider a1pa offers.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: ProviderId,
    pub name: &'static str,
    pub group: Group,
    /// Its account, run through the CLI of its makers (Anthropic, OpenAI).
    pub account: Option<ConnectorKind>,
    /// Its key, called by a1pa's own loop (Anthropic, OpenAI).
    pub key: Option<ConnectorKind>,
    /// The page of its console where its owner makes a key; None: it takes none, or its docs
    /// name no such page.
    pub keys_at: Option<&'static str>,
    /// Its brand mark, by its Simple Icons name (the window draws it beside its name); None:
    /// the set has no mark of its own for it, and a neutral icon stands in.
    pub mark: Option<&'static str>,
}

/// A preset's brand mark, by its name in Simple Icons (16.37.0): the provider's own mark, or
/// its maker's for a product the set has no mark of (Junie, Antigravity). None where the set has
/// neither (Groq, xAI, among others): never a lookalike.
pub fn mark_of(preset: &str) -> Option<&'static str> {
    Some(match preset {
        "openrouter" => "openrouter",
        "deepseek" => "deepseek",
        "mistral" | "vibe" => "mistralai",
        "google" | "gemini" => "googlegemini",
        "ollama" => "ollama",
        "lmstudio" => "lmstudio",
        "vllm" => "vllm",
        "copilot" => "githubcopilot",
        "cursor" => "cursor",
        "qwen" => "qwen",
        "kimi" => "kimi",
        "junie" => "jetbrains",
        "opencode" | "opencode-server" => "opencode",
        "antigravity" => "google",
        _ => return None,
    })
}

/// The page where a service's owner makes a key, as each one's docs link it (read on
/// 2026-11-09). Cerebras and abliteration.ai link only their console's home, where the keys are
/// a click away.
fn keys_at(preset: &str) -> Option<&'static str> {
    Some(match preset {
        "abliteration" => "https://abliteration.ai/console",
        "openrouter" => "https://openrouter.ai/keys",
        "groq" => "https://console.groq.com/keys",
        "together" => "https://api.together.ai/settings/projects/~current/api-keys",
        "fireworks" => "https://app.fireworks.ai/settings/users/api-keys",
        "deepseek" => "https://platform.deepseek.com/api_keys",
        "mistral" => "https://console.mistral.ai/api-keys",
        "xai" => "https://console.x.ai",
        "google" => "https://aistudio.google.com/apikey",
        "cerebras" => "https://cloud.cerebras.ai",
        _ => return None,
    })
}

/// Every provider, in the order they are offered. Built once: the presets are static.
static CATALOG: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let main = [
        Entry {
            id: ProviderId::Anthropic,
            name: "Anthropic",
            group: Group::Main,
            account: Some(ConnectorKind::AnthropicAccount),
            key: Some(ConnectorKind::AnthropicApi),
            // platform.claude.com/docs/en/get-api-key (console.anthropic.com moved there).
            keys_at: Some("https://platform.claude.com/settings/keys"),
            mark: Some("anthropic"),
        },
        Entry {
            id: ProviderId::OpenAi,
            name: "OpenAI",
            group: Group::Main,
            account: Some(ConnectorKind::ChatgptAccount),
            key: Some(ConnectorKind::OpenaiApi),
            // developers.openai.com/api/docs/quickstart.
            keys_at: Some("https://platform.openai.com/api-keys"),
            // OpenAI's own mark: Simple Icons no longer carries it (assets/brands/README.md).
            mark: Some("openai"),
        },
        // A Google account through agy; a Gemini key is the Google Gemini service's row.
        Entry {
            id: ProviderId::Google,
            name: "Google",
            group: Group::Main,
            account: Some(ConnectorKind::GoogleAccount),
            key: None,
            keys_at: None,
            mark: Some("google"),
        },
    ];
    let servers = crate::servers::PRESETS.iter().map(|p| Entry {
        id: ProviderId::Server(p.id),
        name: p.name,
        group: if p.local {
            Group::Machine
        } else {
            Group::Online
        },
        account: None,
        key: None,
        keys_at: keys_at(p.id),
        mark: mark_of(p.id),
    });
    // The services online before the servers of this machine, each in the presets' order.
    let (online, machine): (Vec<Entry>, Vec<Entry>) =
        servers.partition(|e| e.group == Group::Online);
    let agents = crate::agents::PRESETS.iter().map(|p| Entry {
        id: ProviderId::Agent(p.id),
        name: p.name,
        group: Group::Agents,
        account: None,
        key: None,
        keys_at: None,
        mark: mark_of(p.id),
    });
    let own = [
        Entry {
            id: ProviderId::OwnServer(None),
            name: "",
            group: Group::Own,
            account: None,
            key: None,
            keys_at: None,
            mark: None,
        },
        Entry {
            id: ProviderId::OwnAgent(None),
            name: "",
            group: Group::Own,
            account: None,
            key: None,
            keys_at: None,
            mark: None,
        },
    ];
    main.into_iter()
        .chain(online)
        .chain(machine)
        .chain(agents)
        .chain(own)
        .collect()
});

/// Every provider a1pa offers, in their order.
pub fn catalog() -> &'static [Entry] {
    &CATALOG
}

/// A provider of the catalog; None for one set up from nothing or the demo's.
pub fn entry(id: &ProviderId) -> Option<&'static Entry> {
    CATALOG.iter().find(|e| &e.id == id)
}
