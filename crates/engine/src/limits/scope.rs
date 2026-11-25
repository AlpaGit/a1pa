//! What a usage limit binds (docs/CONNECTORS.md §4): every model of an account (its 5 hours, its
//! week), or one model, or one family of models. Claude Code keeps weekly windows for Opus and
//! Sonnet, and says "You've hit your Opus limit"; Codex says "You've hit your usage limit for
//! {model}. Switch to another model now". Either way, the account's other models still answer.

use super::Told;
use crate::connect;
use crate::usage::{self, SPENT};

/// What a usage limit binds.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// Every model of the account.
    Account,
    /// One model, or one family of models (`opus`), by its key.
    Model(String),
}

impl Scope {
    /// The key its windows are kept under (`usage::scope`): None for the whole account.
    pub fn key(&self) -> Option<&str> {
        match self {
            Scope::Account => None,
            Scope::Model(key) => Some(key),
        }
    }

    /// Whether a limit of this scope stops calls to `model`.
    pub fn binds(&self, model: &str) -> bool {
        self.key().is_none_or(|key| connect::binds(key, model))
    }
}

/// What the limit a call on `model` met binds. The used-up windows the call told say it first:
/// one that binds every model makes it the account's, one of this model's (`seven_day_opus`) its
/// own. Else the provider's words: "your Opus limit", "usage limit for gpt-6.1-sol". Else, as
/// nothing says otherwise, the whole account. Whatever it says, it binds `model` itself: the
/// model just refused is never asked again in a loop.
pub fn refusal_scope(model: &str, told: &[Told], text: &str) -> Scope {
    let spent: Vec<&str> = told
        .iter()
        .filter(|t| t.used >= SPENT && !usage::stand_in(&t.name))
        .map(|t| t.name.as_str())
        .collect();
    if spent.iter().any(|name| usage::scope(name).is_none()) {
        return Scope::Account;
    }
    if let Some(key) = spent
        .iter()
        .filter_map(|name| usage::scope(name))
        .find(|key| connect::binds(key, model))
    {
        return Scope::Model(key.to_string());
    }
    said(model, text).map_or(Scope::Account, Scope::Model)
}

/// The model or family a limit's message names, if it is `model`'s.
fn said(model: &str, text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    // agy (a Google account): "You have exhausted your quota on this model.": the model asked.
    if lower.contains("quota on this model") {
        // Owned: the scope keeps the model's id.
        return Some(model.to_string());
    }
    let model_lower = model.to_lowercase();
    // "You've hit your usage limit for gpt-6.1-sol. Switch to another model now": that
    // model's own limit. The name runs to the end of its sentence ("6.1" holds a dot).
    if let Some(at) = lower.find("limit for ") {
        let rest = &lower[at + "limit for ".len()..];
        let end = [". ", ", ", "\n"]
            .iter()
            .filter_map(|stop| rest.find(stop))
            .min()
            .unwrap_or(rest.len());
        let named = rest[..end]
            .trim()
            .trim_end_matches(['.', ',', '!'])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("-");
        if !named.is_empty() && (named == model_lower || connect::binds(&named, model)) {
            return Some(model.to_string());
        }
    }
    // "You've hit your Opus limit", "Opus weekly limit reached", "your Opus 4.5 limit": the
    // family's.
    let family = connect::range(model)?;
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .collect();
    let named = words.iter().enumerate().any(|(k, w)| {
        *w == family
            && words
                .iter()
                .skip(k + 1)
                .take(3)
                .any(|next| *next == "limit")
    });
    named.then(|| family.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(windows: &[(&str, f32)]) -> Vec<Told> {
        windows
            .iter()
            .map(|(n, u)| Told {
                name: n.to_string(),
                used: *u,
                resets_at: None,
            })
            .collect()
    }

    #[test]
    fn a_family_window_used_up_binds_its_family() {
        // Claude Code's rate limit event for an Opus refusal: the account's windows have room.
        let t = told(&[
            ("five_hour", 0.3),
            ("seven_day", 0.5),
            ("seven_day_opus", 1.0),
        ]);
        assert_eq!(
            refusal_scope("opus", &t, "You've hit your Opus limit"),
            Scope::Model("opus".into())
        );
        // The API's name of the same family.
        assert_eq!(
            refusal_scope("claude-opus-5-5", &t, ""),
            Scope::Model("opus".into())
        );
        let t = told(&[("seven_day_sonnet", 1.0)]);
        assert_eq!(
            refusal_scope("sonnet", &t, ""),
            Scope::Model("sonnet".into())
        );
    }

    #[test]
    fn an_account_window_used_up_binds_every_model() {
        let t = told(&[("five_hour", 1.0), ("seven_day_opus", 1.0)]);
        assert_eq!(refusal_scope("opus", &t, ""), Scope::Account);
        let t = told(&[("seven_day", 0.999)]);
        assert_eq!(
            refusal_scope("opus", &t, "You've hit your Opus limit"),
            Scope::Account,
            "the windows say more than the words"
        );
    }

    #[test]
    fn the_words_name_the_model_when_no_window_does() {
        // agy's words: the other models of the Google account still answer.
        assert_eq!(
            refusal_scope(
                "gemini-4-neon",
                &[],
                "You have exhausted your quota on this model."
            ),
            Scope::Model("gemini-4-neon".into())
        );
        let codex = "You've hit your usage limit for gpt-6.1-sol. Switch to another model now, or try again at 8:30 PM.";
        assert_eq!(
            refusal_scope("gpt-6.1-sol", &told(&[("limit", 1.0)]), codex),
            Scope::Model("gpt-6.1-sol".into())
        );
        assert_eq!(
            refusal_scope(
                "gpt-6.1-sol",
                &[],
                "You've hit your usage limit for GPT-6.1 Sol. Try again later."
            ),
            Scope::Model("gpt-6.1-sol".into())
        );
        assert_eq!(
            refusal_scope(
                "opus",
                &[],
                "You've hit your Opus limit \u{b7} resets 3:45pm"
            ),
            Scope::Model("opus".into())
        );
        assert_eq!(
            refusal_scope("sonnet", &[], "Sonnet weekly limit reached, resets Tue 9am"),
            Scope::Model("sonnet".into())
        );
        assert_eq!(
            refusal_scope("opus", &[], "You've hit your Opus 4.5 limit"),
            Scope::Model("opus".into())
        );
    }

    #[test]
    fn the_allowance_of_the_calls_model_binds_that_model() {
        // Claude Code's per-model weekly allowance, as the call on Opus told it
        // (`usage::of_call`): Opus waits, Sonnet answers.
        let t = told(&[("five_hour", 0.3), ("seven_day_overage_included:opus", 1.0)]);
        assert_eq!(refusal_scope("opus", &t, ""), Scope::Model("opus".into()));
    }

    #[test]
    fn what_names_no_model_of_the_call_binds_the_account() {
        for text in [
            "You've hit your 5-hour limit, resets 3am (Europe/Paris)",
            "You've hit your usage limit. Try again at 8:30 PM.",
            "Claude AI usage limit reached|1794500000",
            // Another model's words never set aside this one alone: it was the one refused.
            "You've hit your usage limit for gpt-6-luna. Switch to another model now.",
            "You've hit your Sonnet limit",
            "usage limit for this month",
        ] {
            assert_eq!(
                refusal_scope("gpt-6.1-sol", &[], text),
                Scope::Account,
                "{text}"
            );
        }
        assert_eq!(
            refusal_scope("opus", &[], "You've hit your Sonnet limit"),
            Scope::Account
        );
        // A window of another model does not say why this one was refused.
        let t = told(&[("seven_day_sonnet", 1.0)]);
        assert_eq!(refusal_scope("opus", &t, ""), Scope::Account);
    }

    #[test]
    fn a_scope_binds_its_models() {
        let opus = Scope::Model("opus".into());
        assert!(opus.binds("opus") && opus.binds("claude-opus-5-5"));
        assert!(!opus.binds("sonnet"));
        let sol = Scope::Model("gpt-6.1-sol".into());
        assert!(sol.binds("gpt-6.1-sol"));
        assert!(!sol.binds("gpt-6-sol"), "another model of the same range");
        assert!(Scope::Account.binds("anything"));
    }
}
