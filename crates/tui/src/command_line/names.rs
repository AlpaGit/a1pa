//! What a command line names, checked against what a1pa knows before anything starts: a model
//! (`connector/model`), a ready-made agent or a preset, folders, a conversation; one that is not
//! there is said with those that are.

use std::path::PathBuf;

use alpaa_core::Pick;
use alpaa_engine::command_line::said;
use alpaa_engine::config::Config;
use alpaa_engine::conversations::Meta;
use alpaa_engine::host::Front;
use alpaa_engine::ready::Agent;

/// How many models, agents and presets a line that names a wrong one lists, at most.
const NAMED: usize = 24;

/// The conversation of this id, as last known (never one in the trash).
pub(super) fn known(front: &Front, id: &str) -> Option<Meta> {
    front.known_conversation(id).filter(|m| m.trashed.is_none())
}

/// Whether conversation `id` is `caller` or one of those that started it (a chain of parents):
/// it rests only once the caller's turn, which waits on this command, ends.
pub(super) fn above(front: &Front, caller: &str, id: &str) -> bool {
    // Owned: each step's parent comes out of a meta copied from the front end's list (one at a
    // time, a short chain, once per command).
    let mut at = Some(caller.to_string());
    // A bounded walk up: a chain of children is never longer.
    for _ in 0..64 {
        let Some(c) = at else {
            return false;
        };
        if c == id {
            return true;
        }
        at = front.known_conversation(&c).and_then(|m| m.launched_by);
    }
    false
}

/// A model of a connector as the picker names them, when the connector offers it; Err: none,
/// said with those a1pa knows.
pub(super) fn picked(front: &Front, connector: &str, model: &str) -> Result<Pick, String> {
    let views = front.known_connectors();
    let offers = views
        .iter()
        .find(|v| v.config.id == connector)
        .is_some_and(|v| {
            alpaa_engine::connect::Offering::of(v)
                .models()
                .contains(&model)
        });
    if offers {
        return Ok(Pick {
            // Owned: the pick travels to the host.
            connector: connector.to_string(),
            model: model.to_string(),
            effort: None,
            speed: None,
        });
    }
    // Allocated: the names said, once, before the command ends.
    let named = format!("{connector}/{model}");
    // Allocated: every model's name, said once (each connector's listed, then joined).
    let all: Vec<String> = views
        .iter()
        .flat_map(|v| {
            alpaa_engine::connect::Offering::of(v)
                .models()
                .into_iter()
                .map(|m| format!("{}/{m}", v.config.id))
                .collect::<Vec<_>>()
        })
        .collect();
    Err(match all.is_empty() {
        true => said::no_models().replace("{arg}", &named),
        false => said::no_model()
            .replace("{arg}", &named)
            .replace("{models}", &listed(&all)),
    })
}

/// What `-p` names: a preset by its exact name, or a ready-made agent.
pub(super) enum Named {
    Preset(String),
    Agent(Agent),
}

/// What `-p name` names, as an agent's `start_chat` takes it: a preset of exactly that name whose
/// connector is there (one whose connector is gone is never applied), else a ready-made agent
/// (the user's own run takes one hidden from the agents too), else a preset whatever its case;
/// Err: none, said with those there are.
pub(super) fn named(front: &Front, name: &str) -> Result<Named, String> {
    // Copied: the settings as last known, read once.
    named_in(&front.settings(), name)
}

fn named_in(settings: &Config, name: &str) -> Result<Named, String> {
    let usable = || alpaa_engine::presets::usable(settings).map(|(_, p)| p);
    let preset = |exact: bool| {
        usable().find(|p| match exact {
            true => p.name == name,
            false => p.name.trim().eq_ignore_ascii_case(name.trim()),
        })
    };
    // Copied: the preset's name outlives the settings read, for the host.
    if let Some(p) = preset(true) {
        return Ok(Named::Preset(p.name.clone()));
    }
    if let Some(agent) = Agent::named(name) {
        return Ok(Named::Agent(agent));
    }
    if let Some(p) = preset(false) {
        return Ok(Named::Preset(p.name.clone()));
    }
    // Borrowed: the names, said once.
    let agents: Vec<&str> = Agent::ALL.into_iter().map(Agent::name).collect();
    let presets: Vec<&str> = usable().map(|p| p.name.as_str()).collect();
    let said = match presets.is_empty() {
        true => said::no_agent(),
        false => said::no_agent_presets(),
    };
    Err(said
        .replace("{arg}", name)
        .replace("{agents}", &listed(&agents))
        .replace("{presets}", &listed(&presets)))
}

/// Paths given as typed, made whole from where the command was typed; missing folders are
/// created when possible, and paths that still cannot be created are kept so the agent runs
/// without blocking.
pub(super) fn folders(folders: Vec<PathBuf>) -> Vec<PathBuf> {
    folders
        .into_iter()
        .map(|f| {
            let whole = std::path::absolute(&f).unwrap_or(f);
            match std::fs::metadata(&whole) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => {
                    tracing::warn!(
                        "cli: folder {} is not a directory; continuing without creating it",
                        whole.display()
                    );
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    if let Err(e) = std::fs::create_dir_all(&whole) {
                        tracing::warn!(
                            "cli: could not create folder {} ({e}); continuing anyway",
                            whole.display()
                        );
                    }
                }
                Err(e) => {
                    tracing::warn!(
                        "cli: could not access folder {} ({e}); continuing anyway",
                        whole.display()
                    );
                }
            }
            whole
        })
        // Allocated: the folders for the host.
        .collect()
}

/// Names in a line, `NAMED` at most and the others counted.
pub(super) fn listed(names: &[impl AsRef<str>]) -> String {
    // Borrowed: the names shown, joined once.
    let shown: Vec<&str> = names.iter().take(NAMED).map(AsRef::as_ref).collect();
    let mut line = shown.join(", ");
    if names.len() > NAMED {
        // Allocated: the count of the others, once.
        line.push_str(&format!(", … (+{})", names.len() - NAMED));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line that names too many models lists the first ones and counts the others.
    #[test]
    fn a_long_list_of_names_is_cut_and_counted() {
        let names: Vec<String> = (0..30).map(|k| format!("c/m{k}")).collect();
        let line = listed(&names);
        assert!(line.starts_with("c/m0, c/m1"), "{line}");
        assert!(line.ends_with(", … (+6)"), "{line}");
        assert_eq!(listed(&["a", "b"]), "a, b");
    }

    /// `-p` takes a preset of that very name before the agent of the same name, a ready-made
    /// agent whatever its case, then a preset whatever its case; another name is said with the
    /// agents and the presets.
    #[test]
    fn a_run_names_an_agent_or_a_preset() {
        let mut cfg = Config::default();
        let c = crate::app::tests::connector(
            "c",
            alpaa_engine::config::ConnectorKind::AnthropicApi,
            "C",
            None,
        );
        cfg.connectors.push(c.config);
        let preset = |name: &str| alpaa_engine::presets::Preset {
            name: name.into(),
            connector: "c".into(),
            model: "m".into(),
            effort: None,
            speed: None,
            mode: None,
            when: String::new(),
            more: Default::default(),
        };
        cfg.presets = vec![preset("planner"), preset("Deep")];
        let is_preset =
            |name: &str, of: &str| matches!(named_in(&cfg, name), Ok(Named::Preset(p)) if p == of);
        assert!(is_preset("planner", "planner"));
        assert!(matches!(
            named_in(&cfg, "Planner"),
            Ok(Named::Agent(Agent::Planner))
        ));
        assert!(matches!(
            named_in(&cfg, "explorer"),
            Ok(Named::Agent(Agent::Explorer))
        ));
        assert!(is_preset("deep", "Deep"));
        let Err(said) = named_in(&cfg, "tester") else {
            panic!("no such agent nor preset");
        };
        assert!(
            said.contains("explorer, planner, reviewer, worker"),
            "{said}"
        );
        assert!(said.contains("planner, Deep"), "{said}");
    }
}
