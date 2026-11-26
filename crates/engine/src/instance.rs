//! A connector's own settings changed by the user (docs/CONNECTORS.md §1.5), the same way from the
//! window's editor and the terminal's dialog: for an account, its CLI's program, folder and
//! arguments; for an agent, its command line; for both, its variables and the models added or
//! named by hand. A client of the host is sent no variable's value (a key may be one): a variable
//! it keeps as it is comes back without one, and the host keeps the value it has.

use std::path::PathBuf;

use alpaa_connectors::OfferedModel;
use serde::{Deserialize, Serialize};

use crate::Engine;
use crate::config::{CliSettings, ConnectorConfig, ConnectorKind};

/// What the user set in a connector's own settings.
// Clone: a command of the host carries it, sent again to the next host if need be.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceEdit {
    /// An account's program (empty: the one a1pa finds), or an agent's whole command line
    /// (empty: the one it has).
    pub program: String,
    /// An account's folder (empty: the one a1pa gives it).
    pub folder: String,
    /// An account's arguments, as a command line.
    pub args: String,
    /// Its variables, in their order: each with its value, or none to keep the one it has.
    pub env: Vec<(String, Option<String>)>,
    /// The variables whose value the screen hides, by name.
    pub sensitive: Vec<String>,
    /// The models added or named, one per line (`own_models`).
    pub models: String,
}

impl InstanceEdit {
    /// The editor's fields for connector `c` as it is, its variables' values left out (a client
    /// has none to show).
    pub fn of(c: &ConnectorConfig) -> InstanceEdit {
        // Copied: the edit owns its fields, made once when an editor opens.
        let (program, env, sensitive) = match (&c.agent, &c.cli) {
            (Some(a), _) if c.kind == ConnectorKind::Agent => (
                crate::agents::line(&a.command, &a.args),
                a.env.keys().cloned().collect(),
                a.sensitive.clone(),
            ),
            (_, Some(l)) => (
                l.program.clone().unwrap_or_default(),
                l.env.keys().cloned().collect(),
                l.sensitive.clone(),
            ),
            _ => (String::new(), Vec::new(), Vec::new()),
        };
        InstanceEdit {
            program,
            folder: c
                .config_dir
                .as_ref()
                .map(|d| d.display().to_string())
                .unwrap_or_default(),
            args: c
                .cli
                .as_ref()
                .map(|l| crate::agents::args_line(&l.args))
                .unwrap_or_default(),
            env: env.into_iter().map(|n: String| (n, None)).collect(),
            sensitive,
            models: crate::own_models::text(c),
        }
    }
}

/// Puts `edit` in connector `c` (its account told it offers `told`): whether it now starts
/// otherwise (an agent to read again, an account's sign-in to check again). An agent's command
/// left empty keeps the one it had; the account's folder named in its variables is its folder.
pub fn apply(c: &mut ConnectorConfig, edit: InstanceEdit, told: &[OfferedModel]) -> bool {
    let had = match (&c.agent, &c.cli) {
        (Some(a), _) if c.kind == ConnectorKind::Agent => Some(&a.env),
        (_, Some(l)) => Some(&l.env),
        _ => None,
    };
    // Each variable with its value, the one it has where none came (a client's); a value typed
    // wins over the same name sent bare, wherever each stands.
    // Allocated: the settings keep the variables (a few, once per save).
    let mut env = std::collections::BTreeMap::new();
    for (name, value) in edit.env {
        // Owned: the settings keep the name, trimmed.
        let name = name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        match value {
            Some(value) => {
                env.insert(name, value);
            }
            None => {
                // Copied: the value it has, kept in the settings as they are rewritten.
                if let Some(kept) = had.and_then(|h| h.get(&name)).cloned() {
                    env.entry(name).or_insert(kept);
                }
            }
        }
    }
    // Only the names of variables there are.
    let mut sensitive = edit.sensitive;
    sensitive.retain(|n| env.contains_key(n));
    // Owned: moved into the settings.
    let program = edit.program.trim().to_string();
    let mut moved = false;
    if c.kind == ConnectorKind::Agent {
        let words = crate::agents::words(&program);
        let a = c.agent.get_or_insert_with(Default::default);
        let mut words = words.into_iter();
        if let Some(command) = words.next() {
            // Moved: the settings keep the words typed.
            let rest: Vec<String> = words.collect();
            moved = a.command != command || a.args != rest;
            a.command = command;
            a.args = rest;
        }
        moved |= a.env != env;
        a.env = env;
        a.sensitive = sensitive;
    } else {
        let own = match c.kind {
            ConnectorKind::AnthropicAccount => Some("CLAUDE_CONFIG_DIR"),
            ConnectorKind::ChatgptAccount => Some("CODEX_HOME"),
            _ => None,
        };
        // Owned: moved into the settings, as a path.
        let folder = edit.folder.trim().to_string();
        let named = own
            .and_then(|var| env.remove(var))
            .filter(|d| !d.trim().is_empty());
        let folder = named
            .map(|d| d.trim().to_string())
            .or((!folder.is_empty()).then_some(folder))
            .map(PathBuf::from);
        let cli = CliSettings {
            program: (!program.is_empty()).then_some(program),
            args: crate::agents::words(&edit.args),
            env,
            sensitive,
        };
        moved = !crate::config::same_start(c.cli.as_ref(), Some(&cli)) || c.config_dir != folder;
        c.config_dir = folder;
        c.cli = (!cli.is_default()).then_some(cli);
    }
    let offered = crate::own_models::offered(c, told);
    c.own_models = crate::own_models::read(&offered, &edit.models);
    moved
}

impl Engine {
    /// Saves connector `id`'s own settings; an agent that starts otherwise is read again, an
    /// account's sign-in checked again.
    pub fn edit_instance(&self, id: &str, edit: InstanceEdit) {
        // Copied: what its account told it offers, read inside the settings' change (a dozen
        // models, once per save).
        let told = self
            .inner
            .usage
            .lock()
            .offered(id)
            .map(|o| o.models.clone())
            .unwrap_or_default();
        let mut moved = None;
        self.set_config(|cfg| {
            // An account's or an agent's only: an API key or a server has its own settings.
            if let Some(c) = cfg.connectors.iter_mut().find(|c| c.id == id)
                && (c.kind.is_account() || c.kind == ConnectorKind::Agent)
            {
                moved = Some((c.kind, apply(c, edit, &told)));
            }
        });
        match moved {
            Some((ConnectorKind::Agent | ConnectorKind::GoogleAccount, true)) => {
                self.refresh_models(id)
            }
            Some((_, true)) => self.check_accounts(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AgentSettings;

    fn agent() -> ConnectorConfig {
        let mut c = crate::connect::tests::of(ConnectorKind::Agent);
        c.agent = Some(AgentSettings {
            command: "kiro-cli".into(),
            args: vec!["acp".into()],
            env: [("KIRO_API_KEY".to_string(), "ksk-1".to_string())].into(),
            sensitive: vec!["KIRO_API_KEY".into()],
            ..Default::default()
        });
        c
    }

    /// A variable sent back without a value keeps the one it has (a client's edit), one with a
    /// value takes it, one left out goes; the agent starts otherwise only when its command or
    /// variables change.
    #[test]
    fn an_edit_keeps_what_came_back_without_a_value() {
        let mut c = agent();
        let mut edit = InstanceEdit::of(&c);
        assert_eq!(edit.program, "kiro-cli acp");
        assert_eq!(edit.env, [("KIRO_API_KEY".to_string(), None)]);
        assert!(!apply(&mut c, edit.clone(), &[]), "nothing changed");
        assert_eq!(c.agent.as_ref().unwrap().env["KIRO_API_KEY"], "ksk-1");
        edit.env
            .push(("HTTPS_PROXY".into(), Some("http://p:3128".into())));
        // A value typed wins over the same name sent bare after it; a bare name the host does not
        // know is no variable, and hides nothing.
        edit.env.push(("HTTPS_PROXY".into(), None));
        edit.env.push(("NEW".into(), None));
        edit.sensitive.push("NEW".into());
        assert!(apply(&mut c, edit.clone(), &[]));
        assert_eq!(c.agent.as_ref().unwrap().sensitive, ["KIRO_API_KEY"]);
        let a = c.agent.as_ref().unwrap();
        assert_eq!(
            (
                a.env["KIRO_API_KEY"].as_str(),
                a.env["HTTPS_PROXY"].as_str()
            ),
            ("ksk-1", "http://p:3128")
        );
        edit.env.remove(0);
        edit.program = "kiro-cli acp --agent-engine=v3".into();
        assert!(apply(&mut c, edit, &[]));
        let a = c.agent.as_ref().unwrap();
        assert!(!a.env.contains_key("KIRO_API_KEY"), "left out: gone");
        assert_eq!(a.args, ["acp", "--agent-engine=v3"]);
    }

    /// An account: its program, folder (or the one its variables name) and arguments; models
    /// added by hand.
    #[test]
    fn an_accounts_edit() {
        let mut c = crate::connect::tests::of(ConnectorKind::AnthropicAccount);
        let edit = InstanceEdit {
            program: "claude-beta".into(),
            args: "--chrome".into(),
            env: vec![("CLAUDE_CONFIG_DIR".into(), Some("D:\\perso".into()))],
            models: "claude-opus-5-5[1m]".into(),
            ..Default::default()
        };
        assert!(apply(&mut c, edit, &[]));
        assert_eq!(c.config_dir, Some(PathBuf::from("D:\\perso")));
        let cli = c.cli.as_ref().unwrap();
        assert_eq!(
            (cli.program.as_deref(), cli.args.as_slice()),
            (Some("claude-beta"), &["--chrome".to_string()][..])
        );
        assert!(cli.env.is_empty(), "the folder went to its field");
        assert_eq!(
            c.own_models.as_ref().unwrap().added,
            ["claude-opus-5-5[1m]"]
        );
    }

    /// A Google account saves its folder from `edit.folder` without stripping `CODEX_HOME` or any
    /// other environment variable.
    #[test]
    fn a_google_accounts_edit_saves_folder_and_keeps_env() {
        let mut c = crate::connect::tests::of(ConnectorKind::GoogleAccount);
        let edit = InstanceEdit {
            folder: "D:\\agy-work".into(),
            env: vec![
                ("CODEX_HOME".into(), Some("D:\\keep-me".into())),
                ("AGY_CLI_FORCE_FILE_TOKEN_STORAGE".into(), Some("0".into())),
            ],
            ..Default::default()
        };
        assert!(apply(&mut c, edit, &[]));
        assert_eq!(c.config_dir, Some(PathBuf::from("D:\\agy-work")));
        let cli = c.cli.as_ref().unwrap();
        assert_eq!(
            cli.env.get("CODEX_HOME").map(String::as_str),
            Some("D:\\keep-me")
        );
        assert_eq!(
            cli.env
                .get("AGY_CLI_FORCE_FILE_TOKEN_STORAGE")
                .map(String::as_str),
            Some("0")
        );
    }

    /// Changing an account's folder or CLI start settings clears stale plan/windows/identity/
    /// cadence and bumps its era (discarding in-flight reads) while keeping spend totals; merely
    /// renaming the account keeps everything intact.
    #[tokio::test(flavor = "multi_thread")]
    async fn changing_an_accounts_folder_resets_usage_state_and_cadence() {
        use std::sync::Arc;
        let dir = tempfile::tempdir().unwrap();
        let factory: crate::Factory = Arc::new(|_: &ConnectorConfig, _: &crate::Build| None);
        let (engine, _rx) = Engine::start_on(
            tokio::runtime::Handle::current(),
            crate::Options {
                paths: crate::config::Paths::in_dir(dir.path()),
                factory,
                pricer: Arc::new(|_, _| 0),
                features: alpaa_memory::prompt::Features::default(),
            },
        );
        let mut c = crate::connect::tests::of(ConnectorKind::GoogleAccount);
        c.id = "google".into();
        c.agent = Some(AgentSettings {
            images: Some(true),
            ..Default::default()
        });
        engine.insert_connector(c);
        {
            let mut u = engine.inner.usage.lock();
            u.offer(
                "google",
                alpaa_connectors::Offer {
                    identity: Some("first@example.com".into()),
                    ..Default::default()
                },
            );
            u.plan("google", "Google AI Pro".into());
            u.window_read("google", "five_hour_gemini", 0.55, Some(3_600));
            u.add(
                "google",
                alpaa_core::Usage {
                    input: 120,
                    ..Default::default()
                },
                0,
                false,
                None,
            );
        }
        let now = crate::limits::now_ms();
        engine
            .inner
            .cadence
            .tried("google", now, Some((now + 300_000, 300_000)));
        let era_before = engine.inner.usage.lock().era("google");

        // Renaming alone keeps plan, windows, era and cadence intact.
        engine.set_config(|cfg| cfg.connectors[0].name = "Google Perso".into());
        assert_eq!(engine.inner.usage.lock().era("google"), era_before);
        assert_eq!(
            engine.inner.usage.lock().current("google").plan.as_deref(),
            Some("Google AI Pro")
        );
        assert!(engine.inner.cadence.kept("google").tried.is_some());

        // Changing the folder resets plan, windows, identity, offer and cadence, bumps era, and
        // preserves spend totals.
        engine.set_config(|cfg| {
            cfg.connectors[0].config_dir = Some(dir.path().join("second-folder"));
        });
        let u = engine.inner.usage.lock();
        assert!(u.era("google") > era_before, "era bumped");
        let cur = u.current("google");
        assert!(cur.plan.is_none());
        assert!(cur.windows.is_empty());
        assert!(cur.identity.is_none());
        assert!(cur.resets.is_none());
        assert_eq!(cur.total.input, 120, "spend totals preserved");
        assert!(u.offered("google").is_none());
        drop(u);
        assert!(
            engine.inner.cadence.kept("google").tried.is_none(),
            "cadence forgotten"
        );
    }
}
