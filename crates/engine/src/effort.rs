//! The reasoning effort of a conversation's model, changed in a keystroke or on the composer's
//! panel: the levels its model takes, least first, and nothing else. There is no "default"
//! level: a conversation that chose none runs at, shows and sends its model's default level
//! (`Offering::default_effort`), by its name. It lives in the conversation's pick
//! (`Pick::effort`): changing it is no change of model (no line in the conversation, nothing
//! asked again).

use crate::Engine;
use crate::connect::Offering;

crate::texts! {
    /// An effort level in a word, after the model's name where it is set.
    effort_word_low { fr: "bas", en: "low" }
    effort_word_medium { fr: "moyen", en: "medium" }
    effort_word_high { fr: "élevé", en: "high" }
    effort_word_xhigh { fr: "très élevé", en: "extra high" }
    effort_word_max { fr: "max", en: "max" }
    /// What the model's panel says for a model without effort levels.
    effort_none { fr: "Ce modèle n'a pas de niveau d'effort", en: "This model has no effort levels" }
    /// What the model's panel says of a model that looks into a conversation's memory on its
    /// own only from some effort up (`Offering::recalls_from`).
    effort_recall {
        fr: "En dessous de l'effort {effort}, ce modèle ne fouille pas sa mémoire de lui-même.",
        en: "Below {effort} effort, this model does not search its memory on its own.",
    }
}

/// What the model's panel says under `model`, whatever the effort in force (its place never
/// moves the slider): the effort from which it looks into a conversation's memory on its own,
/// when the catalog knows one (`Offering::recalls_from`), for a conversation that `compacts`
/// (Smart-Compact off, there is no memory to search, docs/MEMORY.md §9 bis). Allocated: drawn
/// where it is made.
pub fn recall_note(o: &Offering<'_>, model: &str, compacts: bool) -> Option<String> {
    let floor = o.recalls_from(model).filter(|_| compacts)?;
    Some(effort_recall().replace("{effort}", &level_name(floor)))
}

/// An effort level as the model's panel and the composer's button name it: its word, its first
/// letter up ("Élevé"), the same in every interface. Allocated: drawn where it is made.
pub fn level_name(level: &str) -> String {
    let mut chars = word(level).chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The effort a conversation keeps when `level` is chosen for `model`: None for the model's
/// default level (the conversation then follows that default, and nothing is left to put back),
/// else the level. Owned: the pick keeps it (one short word).
pub fn chosen(o: &Offering<'_>, model: &str, level: &str) -> Option<String> {
    (o.default_effort(model) != Some(level)).then(|| level.to_string())
}

/// An effort level in a word, the same in every interface: ours for the levels every catalog
/// names, else the server's own word ("none", "minimal").
pub fn word(level: &str) -> &str {
    match level {
        "low" => effort_word_low(),
        "medium" => effort_word_medium(),
        "high" => effort_word_high(),
        "xhigh" => effort_word_xhigh(),
        "max" => effort_word_max(),
        other => other,
    }
}

/// The level after the one in force for `model` of connector `o` (`current` chosen, else its
/// default level): the next one up, and after the highest the lowest again. None: the model
/// takes no level.
pub fn next_effort(o: &Offering<'_>, model: &str, current: Option<&str>) -> Option<String> {
    let levels = o.efforts(model);
    let at = o.effort_in_force(model, current)?;
    let k = levels.iter().position(|l| *l == at)?;
    // Owned: the pick keeps it (one short word).
    levels.get((k + 1) % levels.len()).map(|l| l.to_string())
}

/// One level up (`up`) or down from the one in force (`current` chosen, else the model's
/// default level); it stops at either end. None: nothing to change (no level, or at that end).
pub fn step_effort(
    o: &Offering<'_>,
    model: &str,
    current: Option<&str>,
    up: bool,
) -> Option<String> {
    let levels = o.efforts(model);
    let at = o.effort_in_force(model, current)?;
    let k = levels.iter().position(|l| *l == at)?;
    let to = if up { k + 1 } else { k.checked_sub(1)? };
    // Owned: the pick keeps it (one short word).
    levels.get(to).map(|l| l.to_string())
}

/// The level at `stop` (from 0, least first) of `model`'s levels, as the panel's slider sets it.
pub fn effort_at(o: &Offering<'_>, model: &str, stop: usize) -> Option<String> {
    // Owned: the pick keeps it (one short word).
    o.efforts(model).get(stop).map(|l| l.to_string())
}

impl Engine {
    /// Sets the effort of conversation `id`'s model (None: the provider's default), or of the
    /// model new conversations start on when none is shown. The next call takes it.
    pub fn set_effort(&self, id: Option<&str>, effort: Option<String>) {
        let pick = match id {
            Some(id) => self.inner.pick_of(id),
            None => self.inner.default_pick(),
        };
        let Some(mut pick) = pick else {
            return;
        };
        pick.effort = effort;
        if let Some(id) = id {
            self.inner
                .convs
                .lock()
                .update(id, |m| m.pick = Some(pick.clone()));
        }
        // New conversations start where the last choice was, as for a model.
        self.inner
            .set_config_quiet(|c| c.default_pick = Some(pick.clone()));
        self.inner.emit_conversations();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::config::Paths;
    use crate::{Options, demo};

    #[test]
    fn both_languages_say_every_level() {
        let levels = super::ALL
            .iter()
            .filter(|(n, ..)| n.starts_with("effort_word"));
        for (name, fr, en) in levels {
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
            assert!(!fr.contains('{') && !en.contains('{'), "{name}");
        }
    }

    /// From the model's default level (none chosen), the levels go up one at a time, and after
    /// the highest the lowest again: no "default" between them. A level the model does not
    /// take counts as its default; a model that takes none has nothing to go round.
    #[test]
    fn the_effort_goes_round_its_levels() {
        let config = crate::connect::tests::of(crate::config::ConnectorKind::AnthropicApi);
        let k = &Offering::settings(&config);
        let m = "claude-opus-5-5";
        let mut at = None;
        let mut seen = Vec::new();
        for _ in 0..6 {
            at = next_effort(k, m, at.as_deref());
            seen.push(at.clone().unwrap_or_default());
        }
        assert_eq!(seen, ["high", "xhigh", "max", "low", "medium", "high"]);
        assert_eq!(next_effort(k, m, Some("turbo")).as_deref(), Some("high"));
        assert_eq!(next_effort(k, "no-such-model", None), None);
        // The demo connector takes them too, for demo runs.
        let demo = demo::connector();
        assert_eq!(
            next_effort(&Offering::settings(&demo), demo::MODEL, Some("low")).as_deref(),
            Some("medium")
        );
    }

    /// A model that looks into its memory on its own only from some effort says from which,
    /// on its panel; one that needs none says nothing.
    #[test]
    fn the_panel_says_from_which_effort_a_model_searches_its_memory() {
        let account = crate::connect::tests::of(crate::config::ConnectorKind::ChatgptAccount);
        let o = &Offering::settings(&account);
        let note = recall_note(o, "gpt-6-luna", true);
        assert!(note.is_some_and(|n| n.contains(&level_name("high"))));
        assert_eq!(
            recall_note(o, "gpt-6-luna", false),
            None,
            "no memory to search"
        );
        assert_eq!(recall_note(o, "gpt-6.1-terra", true), None);
    }

    /// Up and down, one level at a time from the one in force, stopping at either end.
    #[test]
    fn the_effort_steps_up_and_down() {
        let config = crate::connect::tests::of(crate::config::ConnectorKind::AnthropicApi);
        let o = &Offering::settings(&config);
        let m = "claude-opus-5-5";
        assert_eq!(step_effort(o, m, None, true).as_deref(), Some("high"));
        assert_eq!(step_effort(o, m, None, false).as_deref(), Some("low"));
        assert_eq!(
            step_effort(o, m, Some("low"), false),
            None,
            "low is the bottom"
        );
        assert_eq!(step_effort(o, m, Some("max"), true), None, "max is the top");
        assert_eq!(
            step_effort(o, m, Some("high"), true).as_deref(),
            Some("xhigh")
        );
        assert_eq!(step_effort(o, "no-such-model", None, true), None);
    }

    /// Each model runs at a real level when none is chosen: the one its account says, else the
    /// one its provider documents, else "medium", else the middle of its levels; one it takes
    /// no level for has none.
    #[test]
    fn a_model_always_runs_at_a_real_level() {
        use crate::config::ConnectorKind;
        let api = crate::connect::tests::of(ConnectorKind::AnthropicApi);
        let o = Offering::settings(&api);
        assert_eq!(o.default_effort("claude-opus-5-5"), Some("medium"));
        assert_eq!(o.default_effort("claude-sonnet-5-5"), Some("high"));
        assert_eq!(o.effort_in_force("claude-sonnet-5-5", None), Some("high"));
        assert_eq!(
            o.effort_in_force("claude-sonnet-5-5", Some("low")),
            Some("low")
        );
        assert_eq!(
            o.effort_in_force("claude-sonnet-5-5", Some("ultra")),
            Some("high")
        );
        assert_eq!(o.default_effort("no-such-model"), None);
        let openai = crate::connect::tests::of(ConnectorKind::OpenaiApi);
        // GPT-6 Astra's documentation says no default: "medium", which it takes.
        assert_eq!(
            Offering::settings(&openai).default_effort("gpt-6-astra"),
            Some("medium")
        );
        // What an account says wins over the catalog.
        let told = [alpaa_connectors::OfferedModel {
            id: "gpt-6-astra".into(),
            model: "gpt-6-astra".into(),
            efforts: vec!["low".into(), "high".into(), "xhigh".into()],
            default_effort: Some("xhigh".into()),
            ..Default::default()
        }];
        let account = crate::connect::tests::of(ConnectorKind::ChatgptAccount);
        let o = Offering {
            config: &account,
            offered: &told,
        };
        assert_eq!(o.default_effort("gpt-6-astra"), Some("xhigh"));
        // Without a word on it, and without "medium": the lower middle of its levels.
        let told = [alpaa_connectors::OfferedModel {
            id: "m".into(),
            model: "m".into(),
            efforts: vec!["minimal".into(), "low".into(), "high".into(), "max".into()],
            ..Default::default()
        }];
        let o = Offering {
            config: &account,
            offered: &told,
        };
        assert_eq!(o.default_effort("m"), Some("low"));
    }

    /// The effort goes in the conversation's pick and in the default one, without a line in
    /// the conversation; the model stays.
    #[test]
    fn an_effort_is_kept_in_the_pick_and_marks_nothing() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (e, _rx) = Engine::start_on(
            rt.handle().clone(),
            Options {
                paths: Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        e.add_connector(demo::connector());
        let id = e.create().id;
        e.set_pick(
            &id,
            alpaa_core::Pick {
                connector: demo::connector().id,
                model: demo::MODEL.into(),
                effort: None,
                speed: None,
            },
        );
        let meta_of = |e: &Engine| e.conversations().into_iter().find(|m| m.id == id).unwrap();
        let marks_before = meta_of(&e).marks.len();
        e.set_effort(Some(&id), Some("high".into()));
        let meta = meta_of(&e);
        let pick = meta.pick.unwrap();
        assert_eq!(pick.effort.as_deref(), Some("high"));
        assert_eq!(pick.model, demo::MODEL);
        assert_eq!(meta.marks.len(), marks_before);
        assert_eq!(
            e.config().default_pick.and_then(|p| p.effort).as_deref(),
            Some("high")
        );
        e.set_effort(Some(&id), None);
        assert_eq!(meta_of(&e).pick.unwrap().effort, None);
    }
}
