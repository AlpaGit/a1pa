//! The ready-made agents' dropdowns in the settings (`ready`): an agent's model, its effort and
//! its mode, and what its row says it takes now.

use alpaa_core::{Mode, Pick};
use alpaa_engine::ConnectorView;
use alpaa_engine::config::Config;
use alpaa_engine::connect::Offering;
use alpaa_engine::picks::ordered;
use alpaa_engine::ready::{self, Agent, Changed, said};
use alpaa_ui::{Dropdown, MenuEntry, MenuItem, size};
use gpui::{SharedString, WeakEntity};

use super::{Settings, change, rows};
use crate::strings as s;

/// A model's name as people say it, on its connector. Allocated: a few words, drawn once.
pub(super) fn label_of(pick: &Pick, views: &[ConnectorView]) -> String {
    match views.iter().find(|v| v.config.id == pick.connector) {
        Some(v) => Offering::of(v).label(&pick.model, s::demo()),
        // Copied: the model's id, its only name here.
        None => pick.model.clone(),
    }
}

/// What `agent` takes now, as its row says it: hidden, the model fixed, "Automatic: <model>",
/// or that nothing can run it.
pub(super) fn taken_now(cfg: &Config, agent: Agent, views: &[ConnectorView]) -> SharedString {
    if !ready::shown(cfg, agent) {
        return said::hidden().into();
    }
    let Some((pick, _)) = ready::for_new(cfg, agent, views) else {
        return said::none_can().into();
    };
    let label = label_of(&pick, views);
    match fixed(ready::changed(cfg, agent)) == Some((pick.connector.as_str(), &pick.model)) {
        true => label.into(),
        // Allocated: the value's words, once per drawing.
        false => said::automatic_now().replace("{model}", &label).into(),
    }
}

/// The model the user fixed, if any: its connector and its id.
pub(super) fn fixed(set: Option<&Changed>) -> Option<(&str, &str)> {
    let set = set?;
    Some((set.connector.as_deref()?, set.model.as_deref()?))
}

/// The model's dropdown: Automatic (what its rule takes now), or a model of a connector.
pub(super) fn model_menu(
    agent: Agent,
    set: Option<&Changed>,
    now: Option<&Pick>,
    views: &[ConnectorView],
    weak: WeakEntity<Settings>,
) -> Dropdown {
    let value: SharedString = match (fixed(set), now) {
        (Some((c, m)), _) => {
            // Owned: a pick named for its label.
            let pick = Pick {
                connector: c.to_string(),
                model: m.to_string(),
                effort: None,
                speed: None,
            };
            label_of(&pick, views).into()
        }
        // Allocated: the value's words, once per drawing.
        (None, Some(now)) => said::automatic_now()
            .replace("{model}", &label_of(now, views))
            .into(),
        (None, None) => said::automatic().into(),
    };
    // Owned: the menu's closure keeps the model fixed, past the frame's copy of the settings.
    let chosen = fixed(set).map(|(c, m)| (c.to_string(), m.to_string()));
    Dropdown::new(
        SharedString::from(format!("ready-model-{}", agent.name())),
        value,
    )
    .max_width(rows::column() / 2.)
    .menu_width(size::PICKER_WIDTH)
    .menu_height(size::PALETTE_HEIGHT)
    .entries(move |_, cx| {
        let Some(this) = weak.upgrade() else {
            return Vec::new();
        };
        let model = this.read(cx).model.read(cx);
        let cfg = model.engine.config();
        // Allocated: the menu's entries, once each time it opens.
        let mut entries = Vec::new();
        let item = |label: SharedString, to: Option<(String, String)>| {
            // A weak handle per item (a count): each item's handler owns one.
            let weak = weak.clone();
            let on = chosen == to;
            MenuEntry::Item(MenuItem::new(label).checked(on).on_select(move |_, cx| {
                // Cloned: each choice hands the settings its own model.
                let to = to.clone();
                let _ = weak.update(cx, |this, cx| {
                    change(this, agent, cx, |c| match to {
                        Some((connector, model)) => {
                            c.connector = Some(connector);
                            c.model = Some(model);
                        }
                        None => (c.connector, c.model) = (None, None),
                    });
                    cx.notify();
                });
            }))
        };
        entries.push(item(said::automatic().into(), None));
        for v in &model.connectors {
            let o = Offering::of(v);
            let models = o.models();
            let names = ordered(&v.config.id, &models, &cfg);
            if names.is_empty() {
                continue;
            }
            // Owned: the header's words, once each time the menu opens.
            let header = alpaa_engine::providers::titled(&v.config).into_owned();
            entries.push(MenuEntry::Header(header.into()));
            for m in names {
                // Owned: each item keeps the model it fixes.
                let to = Some((v.config.id.clone(), m.to_string()));
                entries.push(item(o.label(m, s::demo()).into(), to));
            }
        }
        entries
    })
}

/// The effort's dropdown: the effort set (the user's, else the agent's own; the Worker's own,
/// the conversation's), among the levels of the model it runs on now. None: that model takes none.
pub(super) fn effort_menu(
    agent: Agent,
    set: Option<&Changed>,
    now: &Pick,
    views: &[ConnectorView],
    weak: WeakEntity<Settings>,
) -> Option<Dropdown> {
    let view = views.iter().find(|v| v.config.id == now.connector)?;
    // Owned: the menu's closure keeps the efforts past the frame's views.
    let efforts: Vec<String> = Offering::of(view)
        .efforts(&now.model)
        .into_iter()
        .map(str::to_string)
        .collect();
    if efforts.is_empty() {
        return None;
    }
    // The effort set, where this model takes it (else none is sent). Owned: the menu's closure
    // keeps it, for its check.
    let shown: Option<String> = set
        .and_then(|c| c.effort.as_deref())
        .or(agent.effort())
        .filter(|e| efforts.iter().any(|x| x == e))
        .map(str::to_string);
    let value: SharedString = match &shown {
        Some(e) => capitalized(s::effort_word(e)).into(),
        None => own_effort(agent).into(),
    };
    let dropdown = Dropdown::new(
        SharedString::from(format!("ready-effort-{}", agent.name())),
        value,
    )
    .max_width(rows::column() / 2.)
    .entries(move |_, _| {
        let item = |label: SharedString, to: Option<String>| {
            // A weak handle per item (a count): each item's handler owns one.
            let weak = weak.clone();
            let on = shown == to;
            MenuEntry::Item(MenuItem::new(label).checked(on).on_select(move |_, cx| {
                // Cloned: each choice hands the settings its own effort; the agent's own
                // is written as none.
                let to = to.clone().filter(|e| Some(e.as_str()) != agent.effort());
                let _ = weak.update(cx, |this, cx| {
                    change(this, agent, cx, |c| c.effort = to);
                    cx.notify();
                });
            }))
        };
        // Allocated: the menu's entries, once each time it opens.
        let mut entries = Vec::with_capacity(efforts.len() + 1);
        if agent.effort().is_none() {
            entries.push(item(own_effort(agent).into(), None));
        }
        for e in &efforts {
            // Owned: each item keeps the effort it sets.
            entries.push(item(capitalized(s::effort_word(e)).into(), Some(e.clone())));
        }
        entries
    });
    Some(dropdown)
}

/// The effort when none is set: the conversation's for the Worker, else the model's own.
fn own_effort(agent: Agent) -> &'static str {
    match agent.rule() {
        ready::Rule::Own => said::mode_conversation(),
        _ => said::effort_auto(),
    }
}

/// The mode's dropdown: the four that bound it, then the conversation's (the freest, bounded by
/// the conversation that starts it). The agent's own is written as none.
pub(super) fn mode_menu(
    agent: Agent,
    set: Option<&Changed>,
    weak: WeakEntity<Settings>,
) -> Dropdown {
    let shown = set
        .and_then(|c| c.mode)
        .or(agent.mode())
        .unwrap_or(Mode::Full);
    let word = |m: Mode| match m {
        Mode::Full => said::mode_conversation(),
        m => s::mode_label(m),
    };
    Dropdown::new(
        SharedString::from(format!("ready-mode-{}", agent.name())),
        word(shown),
    )
    .max_width(rows::column() / 2.)
    .entries(move |_, _| {
        Mode::ALL
            .into_iter()
            .map(|m| {
                // A weak handle per item (a count): each item's handler owns one.
                let weak = weak.clone();
                MenuEntry::Item(MenuItem::new(word(m)).checked(m == shown).on_select(
                    move |_, cx| {
                        let own = agent.mode().unwrap_or(Mode::Full);
                        let _ = weak.update(cx, |this, cx| {
                            change(this, agent, cx, |c| {
                                c.mode = (m != own).then_some(m);
                                // The user chose in this version: a newer one's mode goes.
                                c.more.remove("mode");
                            });
                            cx.notify();
                        });
                    },
                ))
            })
            .collect()
    })
}

/// An effort's word as a value of its own ("Bas"), where the composer says it after a name
/// ("Opus 5.5 bas"). Allocated: a word, drawn once.
pub(super) fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
