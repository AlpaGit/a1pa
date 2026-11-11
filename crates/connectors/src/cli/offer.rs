//! What an account offers, as its CLI tells it without a model call: who it is signed in as,
//! the models it can use (with the efforts and speeds each takes), and the commands its CLI
//! knows. Claude Code says all of it in its answer to the control request `initialize`, which the
//! read of the plan windows already makes (`claude_limits`); Codex's app server lists its models
//! (`model/list`, `codex_limits`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// An account's offer, as last read (an API key's holds its models alone, as its provider
/// lists them). Cloned only with the plan windows it is read with, which the account's last read
/// keeps while the engine takes its own copy.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    /// Who the account is signed in as (its email, else its organization): a change means
    /// another account behind the same connector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    /// The models it can use, in the order its CLI lists them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<OfferedModel>,
    /// The commands its CLI knows (built in, the user's skills and plugins).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<OfferedCommand>,
}

/// A model an account can use (cloned with its offer).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OfferedModel {
    /// What the CLI takes (`opus`, `claude-opus-4-8`).
    pub id: String,
    /// The model it resolves to (`claude-opus-5-5` for `opus`); the id when the CLI does not
    /// say.
    pub model: String,
    /// The name the CLI shows.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// What the CLI's own model list says of it ("Fastest for quick answers"), in the
    /// provider's words; empty when it says nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// The efforts it takes, least first; empty: none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    /// The effort it runs at when none is asked, as the CLI or its documentation says; None:
    /// neither says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_effort: Option<String>,
    /// The speeds it runs at beyond its normal one, slowest first; empty: normal only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speeds: Vec<OfferedSpeed>,
}

/// A speed a model runs at beyond its normal one (cloned with its offer).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OfferedSpeed {
    /// As every connector names it (`alpaa_core::FAST`, `ULTRAFAST`), else the provider's own
    /// word for a tier of another kind.
    pub id: String,
    /// The provider's name for it, and what it says of it (Codex's "Fast", "2x speed, increased
    /// usage"); empty when it says none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
}

impl OfferedSpeed {
    /// A speed the provider says nothing more of.
    pub fn bare(id: &str) -> OfferedSpeed {
        OfferedSpeed {
            id: id.to_string(),
            ..OfferedSpeed::default()
        }
    }
}

/// A command an account's CLI knows (cloned with its offer).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OfferedCommand {
    /// Its name, without the slash.
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// What it takes after its name (`consent | revoke`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    /// Its other names, which run it as well (`review` for `code-review`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
}

impl OfferedCommand {
    /// Whether `word` (without the slash) runs it: its name, or another name of it.
    pub fn is(&self, word: &str) -> bool {
        self.name == word || self.aliases.iter().any(|a| a == word)
    }
}

impl Offer {
    /// The model `id` resolves to on this account, or that `id` is (an alias or a full id).
    pub fn model(&self, id: &str) -> Option<&OfferedModel> {
        self.models
            .iter()
            .find(|m| m.id == id)
            .or_else(|| self.models.iter().find(|m| m.model == id))
    }
}

/// The offer in Claude Code's answer to `initialize`; None when it says none of it (an older
/// CLI, a fake one).
pub(crate) fn from_claude(init: &Value) -> Option<Offer> {
    // Every field is optional in the answer (an older CLI says less): an absent one reads as
    // empty, and empty ones are left out.
    fn text(v: &Value) -> &str {
        v.as_str().map(str::trim).unwrap_or_default()
    }
    let present = |s: &&str| !s.is_empty();
    let account = &init["account"];
    // Owned: the offer outlives the answer it is read from (it goes to the engine and on to
    // the other interfaces); only what is kept is copied.
    let identity = ["email", "organization"]
        .into_iter()
        .map(|k| text(&account[k]))
        .find(present)
        .map(str::to_string);
    let models: Vec<OfferedModel> = init["models"]
        .as_array()
        .into_iter()
        .flatten()
        // One the account cannot use (a larger window it is not allowed): not offered.
        .filter(|m| m["disabled"] != true)
        .filter_map(|m| {
            let id = Some(text(&m["value"])).filter(present)?;
            let model = Some(text(&m["resolvedModel"]))
                .filter(present)
                .unwrap_or(id);
            let efforts = if m["supportsEffort"] == false {
                Vec::new()
            } else {
                m["supportedEffortLevels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(text)
                    .filter(present)
                    .map(str::to_string)
                    .collect()
            };
            // Its fast mode, which the account offers on this model (docs/CONNECTORS.md §7).
            let speeds = if m["supportsFastMode"] == true {
                vec![OfferedSpeed::bare(alpaa_core::FAST)]
            } else {
                Vec::new()
            };
            Some(OfferedModel {
                id: id.to_string(),
                model: model.to_string(),
                name: text(&m["displayName"]).to_string(),
                about: text(&m["description"]).to_string(),
                default_effort: claude_default_effort(model, &efforts),
                efforts,
                speeds,
            })
        })
        .collect();
    let offer = Offer {
        identity,
        models,
        commands: claude_commands(init),
    };
    (offer != Offer::default()).then_some(offer)
}

/// The commands in Claude Code's answer to `initialize`, as it announces them where it was
/// started: built in, and with the user's settings, the user's own and the folder's
/// (`claude_commands_in`).
pub(crate) fn claude_commands(init: &Value) -> Vec<OfferedCommand> {
    fn text(v: &Value) -> &str {
        v.as_str().map(str::trim).unwrap_or_default()
    }
    // A function rather than a closure: the name it gives back borrows from its argument.
    fn named(v: &Value) -> Option<&str> {
        Some(text(v).trim_start_matches('/')).filter(|s| !s.is_empty())
    }
    init["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let name = named(&c["name"])?;
            // Owned: the offer outlives the answer it is read from (only what is kept).
            let aliases = c["aliases"].as_array().into_iter().flatten();
            Some(OfferedCommand {
                name: name.to_string(),
                description: text(&c["description"]).to_string(),
                hint: text(&c["argumentHint"]).to_string(),
                aliases: aliases.filter_map(named).map(str::to_string).collect(),
            })
        })
        .collect()
}

/// Claude Code's own default effort for `model` (the id an alias resolves to), which its answer
/// to `initialize` does not say: its documentation does (code.claude.com, Model configuration,
/// read 2026-11-09: "high on every model that supports effort, except that Opus 5.5, Sonnet 5.5,
/// and Haiku 5.5 default to medium and Opus 4.7 defaults to xhigh"). None for a model without
/// efforts, or one without that level.
fn claude_default_effort(model: &str, efforts: &[String]) -> Option<String> {
    // A larger window (`[1m]`) and a dated id are the same model.
    let base = model.split('[').next().unwrap_or(model);
    let level = if ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
        .iter()
        .any(|m| base.starts_with(m))
    {
        "medium"
    } else if base.starts_with("claude-opus-4-7") {
        "xhigh"
    } else {
        "high"
    };
    // Owned: the offer keeps it (one short word).
    efforts
        .iter()
        .any(|e| e == level)
        .then(|| level.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Claude Code 2.1.319's answer to `initialize`, for a subscription (shortened: three models
    /// of thirteen, two commands of 55, a description cut short, the account made up; fields
    /// kept as they came).
    const INIT: &str = r#"{"commands":[{"name":"design","description":"Grant or revoke Claude agent access to your Design projects","argumentHint":"consent | revoke","builtin":true},{"name":"code-review","description":"Review the current diff, or a PR number/branch/path target, for correctness bugs (plus reuse/simplification/efficiency cleanups where the model's recipe covers them) at the effort level given first, before any target","argumentHint":"[low|medium|high|xhigh|max|ultra] [--fix] [--comment] [<pr#>|<branch>|<path>] [--max-findings <n>|all]","aliases":["review"],"builtin":true}],"agents":[],"output_style":"default","available_output_styles":["default"],"models":[{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)","description":"Opus 5.5: best for everyday, complex tasks","supportsEffort":true,"supportedEffortLevels":["low","medium","high","xhigh","max"],"supportsAdaptiveThinking":true,"supportsFastMode":true,"supportsAutoMode":true,"supportsThinkingOff":false},{"value":"haiku","resolvedModel":"claude-haiku-5-5","displayName":"Haiku 5.5","description":"Fastest for quick answers","supportsEffort":true,"supportedEffortLevels":["low","medium","high","xhigh","max"],"supportsAdaptiveThinking":true,"supportsAutoMode":true,"supportsThinkingOff":false},{"value":"claude-haiku-4-5-20251001","resolvedModel":"claude-haiku-4-5-20251001","displayName":"Haiku 4.5","description":"Fastest for quick answers","supportsThinkingOff":true},{"value":"claude-opus-4-6","resolvedModel":"claude-opus-4-6","displayName":"Opus 4.6","description":"Best for everyday, complex tasks","supportsEffort":true,"supportedEffortLevels":["low","medium","high","max"],"supportsAdaptiveThinking":true,"supportsAutoMode":true,"supportsThinkingOff":true}],"account":{"email":"someone@example.com","organization":"someone@example.com's Organization","subscriptionType":"Claude Ultra","apiProvider":"firstParty"},"pid":4242,"claude_code_version":"2.1.319","current_permission_mode":"default"}"#;

    #[test]
    fn an_accounts_models_commands_and_identity_without_a_model_call() {
        let init: Value = serde_json::from_str(INIT).unwrap();
        let offer = from_claude(&init).expect("an offer");
        assert_eq!(offer.identity.as_deref(), Some("someone@example.com"));
        let ids: Vec<(&str, &str, usize, usize)> = offer
            .models
            .iter()
            .map(|m| {
                let speeds = m.speeds.len();
                (m.id.as_str(), m.model.as_str(), m.efforts.len(), speeds)
            })
            .collect();
        assert_eq!(
            ids,
            [
                ("default", "claude-opus-5-5", 5, 1),
                ("haiku", "claude-haiku-5-5", 5, 0),
                (
                    "claude-haiku-4-5-20251001",
                    "claude-haiku-4-5-20251001",
                    0,
                    0
                ),
                ("claude-opus-4-6", "claude-opus-4-6", 4, 0),
            ],
            "every model, what it resolves to, the efforts it takes, and fast mode where it has it"
        );
        assert_eq!(offer.models[0].speeds[0].id, alpaa_core::FAST);
        let defaults: Vec<Option<&str>> = offer
            .models
            .iter()
            .map(|m| m.default_effort.as_deref())
            .collect();
        assert_eq!(
            defaults,
            [Some("medium"), Some("medium"), None, Some("high")],
            "the default effort Claude Code's documentation gives each model, none without efforts"
        );
        assert_eq!(
            offer.model("claude-opus-4-6").map(|m| m.efforts.join(" ")),
            Some("low medium high max".to_string()),
            "a model without xhigh says so"
        );
        assert_eq!(
            offer.model("claude-haiku-5-5").map(|m| m.id.as_str()),
            Some("haiku"),
            "a full id finds the alias that resolves to it"
        );
        let said: Vec<&str> = offer.models.iter().map(|m| m.about.as_str()).collect();
        assert_eq!(
            said,
            [
                "Opus 5.5: best for everyday, complex tasks",
                "Fastest for quick answers",
                "Fastest for quick answers",
                "Best for everyday, complex tasks",
            ],
            "what Claude Code's own list says of each model"
        );
        assert_eq!(offer.commands.len(), 2);
        assert_eq!(offer.commands[0].name, "design");
        assert_eq!(offer.commands[0].hint, "consent | revoke");
        let review = &offer.commands[1];
        assert_eq!(
            (review.name.as_str(), review.aliases.as_slice()),
            ("code-review", ["review".to_string()].as_slice()),
            "a command's other names, which run it as well"
        );
    }

    /// A model the account cannot use is not offered.
    #[test]
    fn a_disabled_model_is_left_out() {
        let init = serde_json::json!({"models": [
            {"value": "opus[1m]", "resolvedModel": "claude-opus-5-5", "displayName": "Opus (1M context)", "disabled": true},
            {"value": "sonnet", "resolvedModel": "claude-sonnet-5-5", "displayName": "Sonnet"}
        ]});
        let offer = from_claude(&init).expect("an offer");
        let ids: Vec<&str> = offer.models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["sonnet"]);
    }

    #[test]
    fn an_answer_without_an_offer_has_none() {
        let fake = serde_json::json!({"commands": [], "account": {"subscriptionType": "max"}});
        assert_eq!(from_claude(&fake), None);
        let org = serde_json::json!({"account": {"organization": "Team"}});
        assert_eq!(
            from_claude(&org).and_then(|o| o.identity).as_deref(),
            Some("Team"),
            "no email: the organization tells who it is"
        );
    }
}
