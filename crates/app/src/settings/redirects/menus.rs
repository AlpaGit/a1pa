//! Dropdown menus for permanent model redirections (`redirects`): account-agnostic source model
//! picker (families then deduplicated models), target connector/model picker grouped by account,
//! and optional effort selector.

use alpaa_engine::connect::Offering;
use alpaa_engine::picks::ordered;
use alpaa_engine::redirect::{self, said};
use alpaa_ui::{Dropdown, MenuEntry, MenuItem, size};
use gpui::{App, Context, SharedString, WeakEntity};

use crate::settings::{Settings, rows};
use crate::strings as s;

/// Capitalizes an effort word ("bas" into "Bas") for standalone dropdown labels.
pub(super) fn effort_title(word: &str) -> String {
    let mut chars = word.chars();
    // Allocated: one short word, once per dropdown rendered.
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Builds the account-agnostic source menu (families first, then deduplicated specific models).
pub(super) fn source_entries(
    this: &Settings,
    current: Option<&str>,
    on_pick: impl Fn(&mut Settings, String, &mut Context<Settings>) + 'static,
    cx: &App,
    weak: WeakEntity<Settings>,
) -> Vec<MenuEntry> {
    let model = this.model.read(cx);
    let options = redirect::sources(&model.connectors, s::demo());
    // Shared across items in this menu closure on the UI thread.
    let on_pick = std::rc::Rc::new(on_pick);
    // Allocated: one menu entry per family and per deduplicated model, once when the menu opens.
    let mut entries = Vec::with_capacity(options.len() + 2);
    let mut in_families = false;
    let mut in_models = false;
    for opt in options {
        if opt.family && !in_families {
            entries.push(MenuEntry::Header(said::families().into()));
            in_families = true;
        } else if !opt.family && !in_models {
            entries.push(MenuEntry::Header(said::models().into()));
            in_models = true;
        }
        let checked = current.is_some_and(|c| c.eq_ignore_ascii_case(&opt.id));
        let on_pick = std::rc::Rc::clone(&on_pick);
        let weak = weak.clone();
        let id = opt.id;
        entries.push(MenuEntry::Item(
            MenuItem::new(opt.label)
                .checked(checked)
                .on_select(move |_, cx| {
                    // Cloned: the selected input id is handed to the callback.
                    let id = id.clone();
                    let _ = weak.update(cx, |this, cx| {
                        on_pick(this, id, cx);
                        cx.notify();
                    });
                }),
        ));
    }
    entries
}

/// Builds the target menu grouped by connector (exact account + exact model).
pub(super) fn target_entries(
    this: &Settings,
    current: Option<&(String, String)>,
    on_pick: impl Fn(&mut Settings, String, String, &mut Context<Settings>) + 'static,
    cx: &App,
    weak: WeakEntity<Settings>,
) -> Vec<MenuEntry> {
    let model = this.model.read(cx);
    let cfg = model.engine.config();
    // Shared across items in this menu closure on the UI thread.
    let on_pick = std::rc::Rc::new(on_pick);
    // Allocated: headers and model items, once when the menu opens.
    let mut entries = Vec::new();
    for v in &model.connectors {
        let o = Offering::of(v);
        let models = o.models();
        let names = ordered(&v.config.id, &models, &cfg);
        if names.is_empty() {
            continue;
        }
        // Owned: the connector header text for this menu opening.
        let header = alpaa_engine::providers::titled(&v.config).into_owned();
        entries.push(MenuEntry::Header(header.into()));
        for m in names {
            let checked = current.is_some_and(|(c, cm)| c == &v.config.id && cm == m);
            let on_pick = std::rc::Rc::clone(&on_pick);
            let weak = weak.clone();
            // Owned: each menu item keeps the target connector and model ids.
            let conn = v.config.id.clone();
            let model_id = m.to_string();
            entries.push(MenuEntry::Item(
                MenuItem::new(o.label(m, s::demo()))
                    .checked(checked)
                    .on_select(move |_, cx| {
                        let (conn, model_id) = (conn.clone(), model_id.clone());
                        let _ = weak.update(cx, |this, cx| {
                            on_pick(this, conn, model_id, cx);
                            cx.notify();
                        });
                    }),
            ));
        }
    }
    entries
}

/// Optional effort dropdown for a target `(connector, model)` when that model takes efforts.
pub(super) fn effort_dropdown(
    id: SharedString,
    views: &[alpaa_engine::ConnectorView],
    target: (&str, &str),
    current: Option<&str>,
    prefixed: bool,
    weak: WeakEntity<Settings>,
    on_pick: impl Fn(&mut Settings, Option<String>, &mut Context<Settings>) + 'static,
) -> Option<Dropdown> {
    let (connector, model) = target;
    let v = views.iter().find(|v| v.config.id == connector)?;
    // Owned: effort names live past this frame inside the dropdown closure.
    let levels: Vec<String> = Offering::of(v)
        .efforts(model)
        .into_iter()
        .map(str::to_string)
        .collect();
    if levels.is_empty() {
        return None;
    }
    let shown: Option<String> = current
        .filter(|e| levels.iter().any(|l| l == e))
        .map(str::to_string);
    let label: SharedString = match (&shown, prefixed) {
        (Some(e), true) => said::effort_labeled()
            .replace("{effort}", &effort_title(s::effort_word(e)))
            .into(),
        (None, true) => said::effort_labeled()
            .replace("{effort}", said::effort_keep())
            .into(),
        (Some(e), false) => effort_title(s::effort_word(e)).into(),
        (None, false) => said::effort_keep().into(),
    };
    let on_pick = std::rc::Rc::new(on_pick);
    let mut dropdown = Dropdown::new(id, label).entries(move |_, _| {
        // Allocated: keep + each supported effort level, when the menu opens.
        let mut items = Vec::with_capacity(levels.len() + 1);
        let make = |text: SharedString, to: Option<String>| {
            let weak = weak.clone();
            let on_pick = std::rc::Rc::clone(&on_pick);
            let checked = shown == to;
            MenuEntry::Item(
                MenuItem::new(text)
                    .checked(checked)
                    .on_select(move |_, cx| {
                        let to = to.clone();
                        let _ = weak.update(cx, |this, cx| {
                            on_pick(this, to, cx);
                            cx.notify();
                        });
                    }),
            )
        };
        items.push(make(said::effort_keep().into(), None));
        for e in &levels {
            items.push(make(
                effort_title(s::effort_word(e)).into(),
                Some(e.clone()),
            ));
        }
        items
    });
    if prefixed {
        dropdown = dropdown.max_width(rows::column() * 0.28);
    } else {
        dropdown = dropdown.menu_width(size::MENU_WIDTH);
    }
    Some(dropdown)
}
