//! What an agent told at `initialize` that changes how a call goes, and the choices a session
//! offers: its models (`configOptions` of category `model`, else the older `models` list that
//! some agents still send), their efforts (`thought_level`) and its profiles (`mode`, else the
//! older `modes`).

use serde_json::{Value, json};

/// How the agent takes a system prompt of the client's (`sessionCapabilities.systemPrompt`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum System {
    /// In place of its own.
    Override,
    /// After its own.
    Append,
    /// After its own, by Antigravity's own field of the session's opening
    /// (`_meta.antigravity.systemPrompt.append`, which its `initialize` announces).
    Meta,
    /// Not at all: it goes at the head of the prompt.
    None,
}

/// What `initialize` said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AgentCaps {
    pub images: bool,
    pub load: bool,
    /// `session/resume`: the session goes on without its history replayed.
    pub resume: bool,
    /// Frees the active session without deleting its persisted history.
    pub close: bool,
    /// `session/fork` (unstable in the protocol): a new session from another's history.
    pub fork: bool,
    pub http: bool,
    pub dirs: bool,
    pub system: System,
    /// Antigravity's own extension (`_meta.antigravity`, which agy and the ACP server of
    /// Antigravity's IDE extension announce): it words some failures and its plan's limit as the
    /// reply of a turn it ends well (`antigravity::failure`, `antigravity::limit`).
    pub antigravity: bool,
}

impl AgentCaps {
    pub(super) fn of(init: &Value) -> AgentCaps {
        let caps = &init["agentCapabilities"];
        let session = &caps["sessionCapabilities"];
        let prompt = &session["systemPrompt"];
        let system = if prompt["mode"]["override"].is_object() {
            System::Override
        } else if prompt.is_object() {
            System::Append
        } else if caps["_meta"]["antigravity"]["systemPrompt"]["append"] == true {
            System::Meta
        } else {
            System::None
        };
        AgentCaps {
            images: caps["promptCapabilities"]["image"] == true,
            load: caps["loadSession"] == true,
            resume: session["resume"].is_object(),
            close: session["close"].is_object(),
            fork: session["fork"].is_object(),
            http: caps["mcpCapabilities"]["http"] == true,
            dirs: session["additionalDirectories"].is_object(),
            system,
            antigravity: caps["_meta"]["antigravity"].is_object(),
        }
    }
}

/// What a session's opening takes for the system prompt, as the field to set and its value:
/// `text` in place of the agent's own (`replace`, when it can) or after it. None: the agent
/// takes none, or there is nothing to give.
pub(super) fn system_prompt(
    caps: &AgentCaps,
    text: &str,
    replace: bool,
) -> Option<(&'static str, Value)> {
    if text.trim().is_empty() {
        return None;
    }
    let mode = match (caps.system, replace) {
        (System::None, _) => return None,
        (System::Meta, _) => {
            return Some((
                "_meta",
                json!({"antigravity": {"systemPrompt": {"append": text}}}),
            ));
        }
        (System::Override, true) => "override",
        _ => "append",
    };
    Some((
        "systemPrompt",
        json!({"mode": mode, "content": [{"type": "text", "text": text}]}),
    ))
}

/// A model a session offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Choice {
    pub id: String,
    pub name: String,
}

/// How a session's model is chosen, and what it offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Models {
    /// The option that picks the model (`session/set_config_option`); None: the older
    /// `session/set_model`.
    pub option: Option<String>,
    pub current: Option<String>,
    pub list: Vec<Choice>,
}

impl Models {
    /// The model choice of a session's answer (`session/new`, `load`, `resume`).
    pub(super) fn of(session: &Value) -> Models {
        let option = session["configOptions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|o| o["category"] == "model" && o["type"] == "select");
        if let Some(option) = option {
            let mut list = Vec::new();
            for o in option["options"].as_array().into_iter().flatten() {
                // A group of options, or one.
                match o["options"].as_array() {
                    Some(group) => list.extend(group.iter().filter_map(choice("value"))),
                    None => list.extend(choice("value")(o)),
                }
            }
            return Models {
                option: option["id"].as_str().map(str::to_string),
                current: option["currentValue"].as_str().map(str::to_string),
                list,
            };
        }
        let legacy = &session["models"];
        Models {
            option: None,
            current: legacy["currentModelId"].as_str().map(str::to_string),
            list: legacy["availableModels"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(choice("modelId"))
                .collect(),
        }
    }

    /// The request that sets `model` on `session`, unless it runs already. One the session does
    /// not list (added by hand) is asked for all the same: the agent says whether it takes it,
    /// and its own answers when it does not.
    pub(super) fn set(&self, session: &str, model: &str) -> Option<(&'static str, Value)> {
        if self.current.as_deref() == Some(model) {
            return None;
        }
        Some(match &self.option {
            Some(id) => (
                "session/set_config_option",
                json!({"sessionId": session, "configId": id, "value": model}),
            ),
            None => (
                "session/set_model",
                json!({"sessionId": session, "modelId": model}),
            ),
        })
    }
}

/// How a session's reasoning effort is chosen: its option of category `thought_level`, which
/// an agent may offer for some models only (it comes with the model's options).
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Efforts {
    option: String,
    current: Option<String>,
    pub list: Vec<String>,
}

impl Efforts {
    /// The effort choice of a session's options (`session/new`, `load`, `resume`, or the
    /// answer to `session/set_config_option`, which gives them all again); None: none offered.
    pub(super) fn of(answer: &Value) -> Option<Efforts> {
        let option = answer["configOptions"]
            .as_array()?
            .iter()
            .find(|o| o["category"] == "thought_level" && o["type"] == "select")?;
        // Owned: the levels outlive the answer they were read from (a handful of words).
        let mut list = Vec::new();
        for o in option["options"].as_array().into_iter().flatten() {
            match o["options"].as_array() {
                Some(group) => list.extend(group.iter().filter_map(choice("value")).map(|c| c.id)),
                None => list.extend(choice("value")(o).map(|c| c.id)),
            }
        }
        Some(Efforts {
            // Owned: the call keeps the option's id until it sets it.
            option: option["id"].as_str()?.to_string(),
            // Owned: the call compares it after the answer is gone.
            current: option["currentValue"].as_str().map(str::to_string),
            list,
        })
    }

    /// The request that sets `effort` on `session`, when it is offered and not set already.
    pub(super) fn set(&self, session: &str, effort: &str) -> Option<(&'static str, Value)> {
        if self.current.as_deref() == Some(effort) || !self.list.iter().any(|e| e == effort) {
            return None;
        }
        Some((
            "session/set_config_option",
            json!({"sessionId": session, "configId": self.option, "value": effort}),
        ))
    }
}

/// A profile a session offers: the agent's own way of working (Kiro's agents, another agent's
/// modes), its name and what the agent says of it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Profile {
    pub id: String,
    pub name: String,
    pub about: Option<String>,
}

/// How a session's profile is chosen: its option of category `mode`, else the older `modes`
/// with `session/set_mode`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Profiles {
    /// The option that picks it; None: the older `session/set_mode`.
    option: Option<String>,
    pub current: Option<String>,
    pub list: Vec<Profile>,
}

impl Profiles {
    /// The profile choice of a session's answer (`session/new`, `load`, `resume`, or the answer
    /// to `session/set_config_option`, which gives the options again); empty: none offered.
    pub(super) fn of(answer: &Value) -> Profiles {
        let option = answer["configOptions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|o| o["category"] == "mode" && o["type"] == "select");
        if let Some(option) = option {
            // Owned: the profiles outlive the answer they were read from (a handful).
            let mut list = Vec::new();
            for o in option["options"].as_array().into_iter().flatten() {
                match o["options"].as_array() {
                    Some(group) => list.extend(group.iter().filter_map(profile("value"))),
                    None => list.extend(profile("value")(o)),
                }
            }
            return Profiles {
                // Owned: the call keeps the option's id until it sets it.
                option: option["id"].as_str().map(str::to_string),
                // Owned: compared after the answer is gone.
                current: option["currentValue"].as_str().map(str::to_string),
                list,
            };
        }
        let legacy = &answer["modes"];
        Profiles {
            option: None,
            // Owned: as above.
            current: legacy["currentModeId"].as_str().map(str::to_string),
            list: legacy["availableModes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(profile("id"))
                .collect(),
        }
    }

    /// The request that sets `profile` on `session`, when the session lists it and does not run
    /// it already: one it does not list is never asked for (an agent may take it and not switch).
    pub(super) fn set(&self, session: &str, profile: &str) -> Option<(&'static str, Value)> {
        if self.current.as_deref() == Some(profile) || !self.list.iter().any(|p| p.id == profile) {
            return None;
        }
        Some(match &self.option {
            Some(id) => (
                "session/set_config_option",
                json!({"sessionId": session, "configId": id, "value": profile}),
            ),
            None => (
                "session/set_mode",
                json!({"sessionId": session, "modeId": profile}),
            ),
        })
    }
}

/// A profile read from an option, its id under `key`.
fn profile(key: &'static str) -> impl Fn(&Value) -> Option<Profile> {
    move |o| {
        let id = o[key].as_str()?;
        // Owned: the profiles outlive the answer they were read from (a handful of words).
        Some(Profile {
            id: id.to_string(),
            name: o["name"].as_str().unwrap_or(id).to_string(),
            about: o["description"]
                .as_str()
                .filter(|d| !d.trim().is_empty())
                .map(str::to_string),
        })
    }
}

/// A choice read from an option, its id under `key`.
fn choice(key: &'static str) -> impl Fn(&Value) -> Option<Choice> {
    move |o| {
        let id = o[key].as_str()?;
        Some(Choice {
            // Owned: the choices outlive the answer they were read from.
            id: id.to_string(),
            name: o["name"].as_str().unwrap_or(id).to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_initialize_says() {
        let caps = AgentCaps::of(&json!({"agentCapabilities": {
            "loadSession": true, "promptCapabilities": {"image": true},
            "mcpCapabilities": {"http": true},
            "sessionCapabilities": {"resume": {}, "systemPrompt": {"mode": {"override": {}}}},
        }}));
        assert!(caps.images && caps.load && caps.resume && caps.http && !caps.dirs);
        assert_eq!(caps.system, System::Override);
        let append = AgentCaps::of(
            &json!({"agentCapabilities": {"sessionCapabilities": {"systemPrompt": {}}}}),
        );
        assert_eq!(append.system, System::Append);
        assert_eq!(AgentCaps::of(&json!({})).system, System::None);
        assert_eq!(
            system_prompt(&append, "You are a1pa.", true),
            Some((
                "systemPrompt",
                json!({"mode": "append", "content": [{"type": "text", "text": "You are a1pa."}]})
            ))
        );
        // Antigravity's own field, as agy 1.5.13 announces it.
        let agy = AgentCaps::of(&json!({"agentCapabilities": {
            "_meta": {"antigravity": {"tier": true, "systemPrompt": {"append": true}}},
        }}));
        assert_eq!(
            system_prompt(&agy, "You are a1pa.", true),
            Some((
                "_meta",
                json!({"antigravity": {"systemPrompt": {"append": "You are a1pa."}}})
            ))
        );
        assert_eq!(system_prompt(&caps, "  ", true), None);
        assert_eq!(system_prompt(&AgentCaps::of(&json!({})), "x", true), None);
    }

    /// The model option, grouped or flat, else the older list; set unless it runs already, one
    /// the session does not list (added by hand) included.
    #[test]
    fn a_sessions_models() {
        let m = Models::of(&json!({"configOptions": [
            {"id": "mode", "category": "mode", "type": "select", "options": []},
            {"id": "model", "category": "model", "type": "select", "currentValue": "a",
             "options": [{"group": "g", "name": "G", "options": [{"value": "a", "name": "A"}]},
                         {"value": "b"}]}]}));
        assert_eq!(m.option.as_deref(), Some("model"));
        let ids: Vec<&str> = m.list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(m.set("s", "a"), None, "set already");
        assert!(
            m.set("s", "z").is_some(),
            "added by hand: asked for all the same"
        );
        assert_eq!(
            m.set("s", "b"),
            Some((
                "session/set_config_option",
                json!({"sessionId": "s", "configId": "model", "value": "b"})
            ))
        );
        let old = Models::of(
            &json!({"models": {"currentModelId": "a", "availableModels": [
            {"modelId": "a"}, {"modelId": "b", "name": "Bee"}]}}),
        );
        assert_eq!(old.list[1].name, "Bee");
        assert_eq!(
            old.set("s", "b"),
            Some((
                "session/set_model",
                json!({"sessionId": "s", "modelId": "b"})
            ))
        );
    }

    /// The profile option, grouped or flat, with what the agent says of each, else the older
    /// modes; set only when listed and not running already.
    #[test]
    fn a_sessions_profiles() {
        let p = Profiles::of(&json!({"configOptions": [
            {"id": "model", "category": "model", "type": "select", "options": [{"value": "m"}]},
            {"id": "mode", "name": "Agent", "category": "mode", "type": "select",
             "currentValue": "default", "options": [
                {"value": "default", "name": "Default"},
                {"group": "g", "name": "G", "options": [
                    {"value": "spec", "name": "Spec", "description": "Plans first."}]}]}]}));
        assert_eq!(p.current.as_deref(), Some("default"));
        assert_eq!(
            p.list[1],
            Profile {
                id: "spec".into(),
                name: "Spec".into(),
                about: Some("Plans first.".into())
            }
        );
        assert_eq!(p.set("s", "default"), None, "running already");
        assert_eq!(p.set("s", "nope"), None, "never asked for one not listed");
        assert_eq!(
            p.set("s", "spec"),
            Some((
                "session/set_config_option",
                json!({"sessionId": "s", "configId": "mode", "value": "spec"})
            ))
        );
        let old = Profiles::of(
            &json!({"modes": {"currentModeId": "default", "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "yolo", "name": "YOLO", "description": ""}]}}),
        );
        assert_eq!(old.list[1].about, None, "an empty word says nothing");
        assert_eq!(
            old.set("s", "yolo"),
            Some((
                "session/set_mode",
                json!({"sessionId": "s", "modeId": "yolo"})
            ))
        );
        assert!(Profiles::of(&json!({})).list.is_empty());
    }
}
