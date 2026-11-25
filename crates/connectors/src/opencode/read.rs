//! What OpenCode's server offers, read when the user adds it or asks again: whether it answers
//! (`/global/health`), the models of the providers signed in on it (`/provider`: a model is
//! `provider/model`, its reasoning variants are its efforts), and its agents (`/agent`: those a
//! conversation can work as, `build` and `plan` among them), as the agent's profiles. No session
//! is opened, no model is called.

use reqwest::Method;
use serde_json::Value;

use crate::acp::{AcpConfig, AgentFacts, AgentModel, AgentProfile, ReadFailure};

/// Why the server could not be read: no answer at the address is said by a1pa in the
/// interface's language (`Silent`), the rest in the server's words.
fn failed((status, why): (u16, String)) -> ReadFailure {
    let why = why.trim();
    if status == 0 {
        tracing::info!("opencode: no answer ({why})");
        return ReadFailure::Silent;
    }
    // Allocated: the words the listing keeps.
    ReadFailure::Said(match status {
        401 => format!("HTTP 401: the server refuses its password ({why})"),
        _ => format!("HTTP {status}: {}", crate::classify::clip(why, 300)),
    })
}

/// The models of `providers` (`/provider`'s answer) that a1pa can run: those of the providers
/// signed in, by `provider/model`, with their variants as efforts.
pub(crate) fn models(providers: &Value) -> (Vec<AgentModel>, Option<String>, bool) {
    let connected: Vec<&str> = providers["connected"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    // Allocated: the list a read gives, once per gesture.
    let mut list = Vec::new();
    let mut images = false;
    for p in providers["all"].as_array().into_iter().flatten() {
        let Some(pid) = p["id"].as_str().filter(|id| connected.contains(id)) else {
            continue;
        };
        for (mid, m) in p["models"].as_object().into_iter().flatten() {
            images |= m["capabilities"]["input"]["image"] == true || m["attachment"] == true;
            list.push(AgentModel {
                id: format!("{pid}/{mid}"),
                // Owned: the facts keep them.
                name: m["name"].as_str().unwrap_or(mid).to_string(),
                efforts: m["variants"]
                    .as_object()
                    .map(|v| v.keys().cloned().collect())
                    .unwrap_or_default(),
            });
        }
    }
    // The model a new session runs on: the default of the first provider signed in.
    let current = connected.iter().find_map(|pid| {
        let mid = providers["default"][*pid].as_str()?;
        Some(format!("{pid}/{mid}"))
    });
    (list, current, images)
}

/// The agents a conversation can work as: those not hidden, of the primary kind.
pub(crate) fn agents(listed: &Value) -> Vec<AgentProfile> {
    listed
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["hidden"] != true && matches!(a["mode"].as_str(), Some("primary" | "all")))
        .filter_map(|a| {
            let name = a["name"].as_str()?;
            Some(AgentProfile {
                // Owned: the facts keep them.
                id: name.to_string(),
                name: name.to_string(),
                about: a["description"].as_str().map(str::to_string),
            })
        })
        .collect()
}

/// Reads what the server offers.
pub async fn read_opencode(agent: &AcpConfig) -> Result<AgentFacts, ReadFailure> {
    let server = super::Server::of(agent).map_err(ReadFailure::Said)?;
    let read = async {
        let health = server
            .json(server.request(Method::GET, "/global/health", None))
            .await
            .map_err(failed)?;
        if health["healthy"] != true {
            return Err(ReadFailure::Silent);
        }
        let providers = server
            .json(server.request(Method::GET, "/provider", None))
            .await
            .map_err(failed)?;
        let listed = server
            .json(server.request(Method::GET, "/agent", None))
            .await
            .map_err(failed)?;
        let (models, current, images) = models(&providers);
        if models.is_empty() {
            // Its user signs a provider in on the server's machine.
            return Err(ReadFailure::SignIn("opencode auth login".into()));
        }
        let profiles = agents(&listed);
        let profile = profiles
            .iter()
            .find(|p| p.id == "build")
            .or(profiles.first())
            .map(|p| p.id.clone());
        Ok(AgentFacts {
            plan: None,
            models,
            current,
            profiles,
            profile,
            images,
            sessions: true,
        })
    };
    match tokio::time::timeout(std::time::Duration::from_secs(30), read).await {
        Ok(got) => got,
        Err(_) => Err(ReadFailure::Silent),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Only the providers signed in count; a model is `provider/model`, its variants its
    /// efforts; the first provider's default is the model of a new session; hidden agents and
    /// subagents are no profiles.
    #[test]
    fn the_servers_models_and_agents_are_read() {
        let providers = json!({"connected": ["anthropic"], "default": {"anthropic": "sonnet"},
        "all": [
            {"id": "anthropic", "models": {"sonnet": {"name": "Sonnet",
                "variants": {"high": {}, "max": {}},
                "capabilities": {"input": {"image": true}}}}},
            {"id": "openai", "models": {"gpt": {"name": "GPT"}}}
        ]});
        let (list, current, images) = models(&providers);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "anthropic/sonnet");
        assert_eq!(list[0].efforts, ["high", "max"]);
        assert_eq!(current.as_deref(), Some("anthropic/sonnet"));
        assert!(images);
        let listed = json!([{"name": "build", "mode": "primary"},
            {"name": "plan", "mode": "primary", "description": "Reads only"},
            {"name": "general", "mode": "subagent"}, {"name": "x", "mode": "all", "hidden": true}]);
        let ids: Vec<String> = agents(&listed).into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["build", "plan"]);
    }
}
