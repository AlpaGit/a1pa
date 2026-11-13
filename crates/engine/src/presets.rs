//! Presets: a named set of choices (a connector, a model, its effort and speed, a mode) with
//! the user's note on when to use it. Applying one writes its values into the conversation's
//! choice and forgets it: no preset is ever "in force", nothing follows what changed since, and
//! none carries a prompt. Saved from the model's list in one gesture, renamed and noted in the
//! settings, listed first in every picker, and given with their notes to the agents
//! (`list_models`), which start a chat as one by its name (`start_chat`'s `agent`, its values
//! copied into the child's choice, what is passed beside winning). The same in every
//! interface. Kept in the settings file (`[[preset]]`), nothing written without one.

use alpaa_core::{Mode, Pick};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::connect::Offering;
use crate::{ConnectorView, effort, speed};
use crate::{Engine, Inner};

/// The texts of the presets, as functions in the interface's language, and the same table by
/// name for the phone's page (`phone::web`).
macro_rules! words {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match crate::lang::current() {
                    crate::lang::Lang::Fr => $fr,
                    crate::lang::Lang::En => $en,
                }
            }
        )*

        /// Every text by name, in French and in English.
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

words! {
    /// The heading of the presets, first in the model's list and in the settings.
    presets_title { fr: "Préréglages", en: "Presets" }
    /// The gesture that saves the conversation's choice as a preset.
    preset_save { fr: "Enregistrer comme préréglage", en: "Save as preset" }
    /// A palette entry: apply preset `{name}` to the conversation.
    preset_entry { fr: "Préréglage : {name}", en: "Preset: {name}" }
    /// The note's field, as its placeholder says it.
    preset_when_hint {
        fr: "Quand l'utiliser, par exemple pour une revue indépendante d'un diff",
        en: "When to use it, say for an independent review of a diff"
    }
    /// A preset whose connector was removed since: shown, never applied.
    preset_gone { fr: "Connecteur retiré", en: "Connector removed" }
    /// The settings while there is none: what to do next, in one sentence.
    presets_empty {
        fr: "Enregistre un choix de modèle depuis le sélecteur pour le retrouver ici, et dire aux agents quand le prendre.",
        en: "Save a model choice from the picker to find it here, and tell the agents when to take it."
    }
    /// The line after the conversation's choice was saved as preset `{name}`.
    preset_saved { fr: "Enregistré comme préréglage « {name} »", en: "Saved as preset \"{name}\"" }
    /// The terminal's line after the conversation's choice was saved (it names none: the host
    /// names it).
    preset_saved_here { fr: "Choix enregistré comme préréglage", en: "Choice saved as a preset" }
    /// The name's field, while it is empty.
    preset_name_hint { fr: "Nom du préréglage", en: "Preset name" }
    /// The settings' action while there is none: the choice of the conversation shown saved.
    preset_save_current { fr: "Enregistrer le choix actuel", en: "Save the current choice" }
    /// Removing a preset in the settings, and the notice after it.
    preset_remove { fr: "Retirer ce préréglage", en: "Remove this preset" }
    preset_removed { fr: "Préréglage retiré", en: "Preset removed" }
    presets_removed_many { fr: "{n} préréglages retirés", en: "{n} presets removed" }
    /// The terminal's presets dialog: its keys' words, and its two lines' labels while one is
    /// changed.
    preset_apply { fr: "appliquer", en: "apply" }
    preset_change { fr: "modifier", en: "change" }
    preset_drop { fr: "retirer", en: "remove" }
    /// N among the other keys (a new preset from the conversation's choice), and alone.
    preset_new { fr: "nouveau", en: "new" }
    preset_new_alone { fr: "enregistrer le choix actuel", en: "save the current choice" }
    preset_name_label { fr: "Nom", en: "Name" }
    preset_back { fr: "retour", en: "back" }
    preset_when_label { fr: "Quand l'utiliser", en: "When to use it" }
}

/// A preset, as the settings file keeps it. Cloned with the settings it is part of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub connector: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<String>,
    /// The coding agent's mode it sets; None: it leaves the conversation's as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    /// The user's note: when to use it, read by the agents too.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub when: String,
    /// What a newer version wrote in it, written back as it was.
    #[serde(flatten, default)]
    pub more: toml::Table,
}

impl Preset {
    /// What a conversation runs on once it is applied. Owned: the conversation keeps it.
    pub fn pick(&self) -> Pick {
        Pick {
            connector: self.connector.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            speed: self.speed.clone(),
        }
    }
}

/// The presets as this version reads them. A mode this version does not know (a newer one's) is
/// kept as written among the keys it does not read, and written back; one without its name, its
/// connector or its model is left out and logged, and the others and the rest of the file still
/// read.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Preset>, D::Error> {
    let list = Vec::<toml::Value>::deserialize(d)?;
    // Owned: the settings keep them.
    Ok(list
        .into_iter()
        .filter_map(|v| {
            let toml::Value::Table(mut t) = v else {
                tracing::warn!("a preset of the settings file is no table");
                return None;
            };
            let unread_mode = t
                .get("mode")
                // Cloned: a value of a few characters, read as a mode.
                .filter(|m| Mode::deserialize((*m).clone()).is_err())
                .is_some();
            let mode = if unread_mode { t.remove("mode") } else { None };
            match Preset::deserialize(toml::Value::Table(t)) {
                Ok(mut p) => {
                    if let Some(mode) = mode {
                        p.more.insert("mode".into(), mode);
                    }
                    Some(p)
                }
                Err(e) => {
                    tracing::warn!("a preset of the settings file does not read: {e}");
                    None
                }
            }
        })
        .collect())
}

/// What preset `p` sets, in words for its line (the model, its effort and speed, its mode, and
/// its account when there are several): the same in every interface but for the names of the
/// modes, which each gives (`mode_name`). Allocated: drawn where it is made.
pub fn summary(
    p: &Preset,
    connectors: &[ConnectorView],
    mode_name: impl Fn(Mode) -> &'static str,
) -> String {
    let view = connectors.iter().find(|c| c.config.id == p.connector);
    let Some(view) = view else {
        return preset_gone().to_string();
    };
    let o = Offering::of(view);
    // Allocated: the line's parts, a few words each, joined once.
    let mut parts = vec![o.label(&p.model, crate::demo::word())];
    let named = crate::search::fold(&p.name);
    if let Some(level) = o.effort_in_force(&p.model, p.effort.as_deref()) {
        parts.push(effort::word(level).to_string());
    }
    if p.speed.is_some() {
        let said = p.speed.as_deref().and_then(|sp| o.speed_name(&p.model, sp));
        parts.push(speed::name(p.speed.as_deref(), said).to_lowercase());
    }
    if let Some(mode) = p.mode {
        parts.push(mode_name(mode).to_lowercase());
    }
    if connectors.len() > 1 {
        // Owned: the account's name, among the parts.
        parts.push(view.config.name.clone());
    }
    // What the name says already (a name made of the model and its effort) is not said twice.
    parts.retain(|part| !named.contains(&crate::search::fold(part)));
    parts.join(", ")
}

/// The presets a picker lists: those whose connector is still there, with their place in the
/// settings. A preset whose connector went shows only in the settings.
pub fn usable(cfg: &Config) -> impl Iterator<Item = (usize, &Preset)> {
    cfg.presets
        .iter()
        .enumerate()
        .filter(|(_, p)| cfg.connector(&p.connector).is_some())
}

/// Renames preset `was` in `list` to `new_name` and sets its note to `when`, both trimmed: a
/// name left empty, or another preset's, keeps the one it had. The one rule of every interface
/// (the engine, a front end's copy shown at once). Whether anything changed.
pub fn rename(list: &mut [Preset], was: &str, new_name: &str, when: &str) -> bool {
    let (new_name, when) = (new_name.trim(), when.trim());
    let taken = list.iter().any(|p| p.name == new_name && p.name != was);
    let Some(p) = list.iter_mut().find(|p| p.name == was) else {
        return false;
    };
    let mut changed = false;
    if !new_name.is_empty() && !taken && p.name != new_name {
        // Owned: the list keeps it.
        p.name = new_name.to_string();
        changed = true;
    }
    if p.when != when {
        // Owned: the list keeps it.
        p.when = when.to_string();
        changed = true;
    }
    changed
}

/// The usable preset an agent names, as `list_models` gave its name: `exact`, in its case only.
pub(crate) fn named<'a>(cfg: &'a Config, name: &str, exact: bool) -> Option<&'a Preset> {
    let name = one_line(name);
    usable(cfg).map(|(_, p)| p).find(|p| {
        let listed = one_line(&p.name);
        match exact {
            true => listed == name,
            false => listed.eq_ignore_ascii_case(&name),
        }
    })
}

/// The user's words on one line for an agent, their line breaks as spaces and their quotes plain.
/// Allocated: a few words, once per preset listed or named.
fn one_line(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('"', "'")
}

/// The same, for a front end that has the connectors' views and not their settings (the
/// terminal's copy of the settings keeps only what orders the models).
pub fn usable_among<'a>(
    presets: &'a [Preset],
    connectors: &'a [ConnectorView],
) -> impl Iterator<Item = (usize, &'a Preset)> + 'a {
    presets
        .iter()
        .enumerate()
        .filter(|(_, p)| connectors.iter().any(|c| c.config.id == p.connector))
}

/// Whether the words typed in a list's filter (`picks::filter_words`) find preset `p`: by its
/// name or its note.
pub fn found(words: &[String], p: &Preset) -> bool {
    crate::picks::matches(words, &p.name, &p.when, "")
}

/// The name a new preset takes: the model's and its effort's, as the composer's button says
/// them ("Opus 5.5 Élevé"), made unique among `taken` by a number after it.
fn new_name(connectors: &[ConnectorView], pick: &Pick, taken: &[Preset]) -> String {
    let base = match connectors.iter().find(|c| c.config.id == pick.connector) {
        Some(view) => {
            let o = Offering::of(view);
            let mut name = o.label(&pick.model, crate::demo::word());
            if let Some(level) = o.effort_in_force(&pick.model, pick.effort.as_deref()) {
                name.push(' ');
                name.push_str(&effort::level_name(level));
            }
            // A speed beyond normal names it too: two presets apart by it read apart.
            if let Some(sp) = pick.speed.as_deref() {
                name.push(' ');
                name.push_str(&speed::name(Some(sp), o.speed_name(&pick.model, sp)).to_lowercase());
            }
            name
        }
        // Copied: the model's id names it, its connector gone.
        None => pick.model.clone(),
    };
    free_name(&base, taken)
}

/// `base`, or `base` numbered when a preset of `taken` has it already.
fn free_name(base: &str, taken: &[Preset]) -> String {
    let free = |name: &str| !taken.iter().any(|p| p.name == name);
    if free(base) {
        // Owned: the preset keeps it.
        return base.to_string();
    }
    (2..)
        // Allocated: each name tried, a few at most.
        .map(|n| format!("{base} {n}"))
        .find(|name| free(name))
        .unwrap_or_else(|| base.to_string())
}

/// What the agents read of the presets in `list_models`, in English, with the user's notes as
/// they wrote them; empty: none saved.
pub(crate) fn for_agents(cfg: &Config, by_name: bool) -> String {
    use std::fmt::Write as _;
    // Allocated: the answer's lines, once per call.
    let mut out = String::new();
    for (_, p) in usable(cfg) {
        if out.is_empty() {
            out.push_str(if by_name {
                "Presets the user saved (to start a chat as one, pass its name as start_chat's agent; what you pass beside it wins):\n"
            } else {
                "Presets the user saved (to start a chat on one, pass its connector, model, effort and mode to start_chat):\n"
            });
        }
        let _ = write!(
            out,
            "  \"{}\": {} {}",
            one_line(&p.name),
            p.connector,
            p.model
        );
        if let Some(e) = &p.effort {
            let _ = write!(out, ", effort {e}");
        }
        if let Some(m) = p.mode.and_then(|m| serde_json::to_value(m).ok()) {
            let _ = write!(out, ", mode {}", m.as_str().unwrap_or_default());
        }
        let when = one_line(&p.when);
        if !when.is_empty() {
            let _ = write!(out, ". When to use it: {when}");
        }
        out.push('\n');
    }
    out
}

impl Inner {
    /// Model `pick` named beside preset choice `preset` (`-m` beside `-p` on the command line,
    /// a person's or an agent's; `model` beside a preset's `agent` in `start_chat`): on the
    /// preset's connector it keeps the preset's effort and speed where its model takes them; what
    /// it names itself stays as it is, as what is passed beside wins everywhere; on another
    /// connector, its own alone.
    pub(crate) fn beside(&self, preset: Pick, pick: Pick) -> Pick {
        if pick.connector != preset.connector {
            return pick;
        }
        let Pick {
            model,
            effort,
            speed,
            ..
        } = pick;
        let carried = Pick {
            connector: preset.connector,
            model,
            effort: preset.effort,
            speed: preset.speed,
        };
        let carried = self.taken_by_model(&self.config.read(), carried);
        Pick {
            effort: effort.or(carried.effort),
            speed: speed.or(carried.speed),
            ..carried
        }
    }
}

impl Engine {
    /// Saves conversation `id`'s choice (none: what new conversations start on) as a preset at
    /// the end of the list: its connector, model, effort and speed, and its mode when it chose
    /// one. Its name says the model and the effort; the settings rename it. None: nothing chosen.
    pub fn save_preset(&self, id: Option<&str>) -> Option<String> {
        let pick = match id {
            Some(id) => self.inner.pick_of(id),
            None => self.inner.default_pick(),
        }?;
        let mode = id.and_then(|id| self.inner.convs.lock().get(id).and_then(|m| m.mode));
        // The same choice saved already: that one, nothing new (its name copied for the answer).
        let same = self
            .inner
            .config
            .read()
            .presets
            .iter()
            .find(|p| p.pick() == pick && p.mode == mode)
            .map(|p| p.name.clone());
        if same.is_some() {
            return same;
        }
        // Copied: the connectors' names and offers, read past the settings' lock.
        let views = self.inner.connector_views();
        let mut name = None;
        self.inner.set_config(|c| {
            let n = new_name(&views, &pick, &c.presets);
            c.presets.push(Preset {
                // Cloned: the preset and the answer each keep the name.
                name: n.clone(),
                connector: pick.connector,
                model: pick.model,
                effort: pick.effort,
                speed: pick.speed,
                mode,
                when: String::new(),
                more: toml::Table::new(),
            });
            name = Some(n);
        });
        name
    }

    /// Applies preset `name` to conversation `id` (none: to what new conversations start on):
    /// its values become the conversation's choice, as if picked by hand, and the preset is
    /// forgotten. Its mode only where a conversation is shown. Nothing for a preset gone, or
    /// whose connector went.
    pub fn apply_preset(&self, id: Option<&str>, name: &str) {
        let Some((pick, mode)) = self.preset_choice(name) else {
            return;
        };
        match id {
            Some(id) => {
                self.set_pick(id, pick);
                if let Some(mode) = mode {
                    self.set_mode(id, Some(mode));
                }
            }
            None => {
                self.models_touched(&pick.connector);
                self.set_config(|c| c.default_pick = Some(pick));
            }
        }
    }

    /// Conversation `id` as the user's own run of the command line makes it (`a1pa-tui run`):
    /// preset `preset`'s choice and mode (`-p`), then `pick`, the model named on the line (`-m`),
    /// beside the preset (`Inner::beside`). Only that conversation changes: a run from a shell is
    /// a moment's, never the model of new conversations.
    pub fn cli_pick(&self, id: &str, preset: Option<&str>, pick: Option<Pick>) {
        let (preset, mode) = match preset.and_then(|name| self.preset_choice(name)) {
            Some((p, mode)) => (Some(p), mode),
            None => (None, None),
        };
        let pick = match (pick, preset) {
            (Some(pick), Some(p)) => Some(self.inner.beside(p, pick)),
            (pick, preset) => pick.or(preset),
        };
        if let Some(pick) = pick {
            self.pick_alone(id, &pick);
        }
        if let Some(mode) = mode {
            self.set_mode(id, Some(mode));
        }
    }

    /// Preset `name`'s choice as it runs now (a model its connector no longer offers: the one
    /// that stands for it there) and its mode; None: no such preset, or its connector went.
    fn preset_choice(&self, name: &str) -> Option<(Pick, Option<Mode>)> {
        let cfg = self.inner.config.read();
        let (_, p) = usable(&cfg).find(|(_, p)| p.name == name)?;
        // Copied: the choice outlives the settings' lock (one preset, a few short words).
        Some((self.inner.offered_pick(&cfg, p.pick()), p.mode))
    }

    /// Renames preset `name` and sets its note (`rename`); nothing is written when nothing
    /// changes.
    pub fn edit_preset(&self, name: &str, new_name: String, when: String) {
        let unchanged = {
            let cfg = self.inner.config.read();
            let mut list = cfg.presets.iter().filter(|p| p.name == name).take(1);
            list.next().is_some_and(|p| {
                // Copied: the one preset, tried apart from the settings (a name another preset
                // has looks free here, and costs one write that changes nothing).
                let mut copy = [p.clone()];
                !rename(&mut copy, name, &new_name, &when)
            })
        };
        if unchanged {
            return;
        }
        self.inner
            .set_config(|c| _ = rename(&mut c.presets, name, &new_name, &when));
    }

    /// Removes preset `name`: where it stood and what it was, for an undo (`put_preset`).
    pub fn remove_preset(&self, name: &str) -> Option<(usize, Preset)> {
        let mut gone = None;
        self.inner.set_config(|c| {
            if let Some(at) = c.presets.iter().position(|p| p.name == name) {
                gone = Some((at, c.presets.remove(at)));
            }
        });
        gone
    }

    /// Puts back a preset removed (an undo), at its place in the list as it is now; under its
    /// name numbered when one of its name came meanwhile.
    pub fn put_preset(&self, at: usize, mut preset: Preset) {
        self.inner.set_config(|c| {
            preset.name = free_name(&preset.name, &c.presets);
            let at = at.min(c.presets.len());
            c.presets.insert(at, preset);
        });
    }
}

#[cfg(test)]
mod tests;
