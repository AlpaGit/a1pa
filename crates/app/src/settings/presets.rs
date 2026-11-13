//! The user's presets in the settings (`alpaa_engine::presets`), a card under their title: each
//! one a row with its name and its note on when to use it, both edited in place and kept as
//! typed, what it sets in one line, and removing it (the notice can put it back). With none, one
//! row says what they are and saves the current choice.

use alpaa_engine::config::Config;
use alpaa_engine::presets::{self, Preset};
use alpaa_ui::{
    ActiveTheme, Button, IconButton, IconName, OneLine, StyledExt, TextArea, TextAreaEvent,
    TextSize, space,
};
use gpui::{
    AnyElement, AppContext, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    SharedString, Styled, Subscription, Task, Window, div, prelude::FluentBuilder,
};

use super::{Settings, SettingsEvent, rows};
use crate::strings as s;

/// How long typing rests before a preset's fields are kept, as for the instructions.
const REST: std::time::Duration = std::time::Duration::from_millis(600);

/// One preset being shown: its two fields, and the name the settings keep for it.
struct Row {
    /// The name the settings file has for it, which the next edit names it by.
    saved: String,
    name: Entity<TextArea>,
    when: Entity<TextArea>,
    _subs: [Subscription; 3],
}

/// The presets' rows, one per preset, kept while their preset is there.
#[derive(Default)]
pub(super) struct PresetRows {
    rows: Vec<Row>,
    save: Option<Task<()>>,
}

impl Settings {
    /// Follows the settings' presets: a row kept for each one still there (its fields, what is
    /// being typed in them, its focus), one made for each new one, in the settings' order. Run
    /// when the page is made and when the model tells a change, never while drawing.
    pub(super) fn sync_presets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.model.read(cx).engine.config().presets;
        let same = self.presets.rows.len() == list.len()
            && self
                .presets
                .rows
                .iter()
                .zip(&list)
                .all(|(r, p)| r.saved == p.name);
        if same {
            return;
        }
        // What was typed and not kept yet is kept first: the rows it was typed in may go.
        self.keep_presets_now(cx);
        let mut old = std::mem::take(&mut self.presets.rows);
        for p in &list {
            match old.iter().position(|r| r.saved == p.name) {
                Some(at) => self.presets.rows.push(old.remove(at)),
                None => self.push_preset(p, window, cx),
            }
        }
        cx.notify();
    }

    fn push_preset(&mut self, p: &Preset, window: &mut Window, cx: &mut Context<Self>) {
        let field = |text: &str,
                     hint: fn() -> &'static str,
                     lines: usize,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            // Owned: the field keeps its text.
            let text = text.to_string();
            cx.new(|cx| {
                let mut t = TextArea::new(window, cx)
                    .placeholder_fn(hint)
                    .max_lines(lines)
                    .submit_on_enter(true)
                    .text_size(TextSize::Md);
                t.set_text(text, cx);
                t
            })
        };
        let name = field(&p.name, presets::preset_name_hint, 1, window, cx);
        let when = field(&p.when, presets::preset_when_hint, 3, window, cx);
        let keep = |this: &mut Settings,
                    _: Entity<TextArea>,
                    ev: &TextAreaEvent,
                    cx: &mut Context<Settings>| {
            if matches!(ev, TextAreaEvent::Changed | TextAreaEvent::Submit) {
                this.keep_presets(cx);
            }
        };
        // Left with a name that is not kept (empty, or another preset's): the kept one again.
        let name_left = |this: &mut Settings,
                         field: Entity<TextArea>,
                         ev: &TextAreaEvent,
                         cx: &mut Context<Settings>| {
            if matches!(ev, TextAreaEvent::Blurred) {
                this.keep_presets_now(cx);
                let saved = this
                    .presets
                    .rows
                    .iter()
                    .find(|r| r.name == field)
                    // Copied: the name kept, put back past the rows' borrow.
                    .map(|r| r.saved.clone());
                if let Some(saved) = saved.filter(|s| field.read(cx).text().trim() != s) {
                    field.update(cx, |f, cx| f.set_text(saved, cx));
                }
            }
        };
        let subs = [
            cx.subscribe(&name, keep),
            cx.subscribe(&when, keep),
            cx.subscribe(&name, name_left),
        ];
        self.presets.rows.push(Row {
            // Owned: the row keeps the name the settings know it by.
            saved: p.name.clone(),
            name,
            when,
            _subs: subs,
        });
    }

    /// Keeps the rows' names and notes once typing rests.
    fn keep_presets(&mut self, cx: &mut Context<Self>) {
        self.presets.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| this.keep_presets_now(cx));
        }));
    }

    /// Keeps the rows' names and notes now: a name left empty, or another preset's, keeps the
    /// one it had (`Engine::edit_preset`).
    fn keep_presets_now(&mut self, cx: &mut Context<Self>) {
        self.presets.save = None;
        // Shared: the engine, called past the rows' borrow.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        // Read once: each row edits a preset of its own.
        let cfg = engine.config();
        for row in &mut self.presets.rows {
            let name = row.name.read(cx).text().trim();
            let when = row.when.read(cx).text().trim();
            let Some(p) = cfg.presets.iter().find(|p| p.name == row.saved) else {
                continue;
            };
            let new_name = if name.is_empty() {
                p.name.as_str()
            } else {
                name
            };
            if new_name == p.name && when == p.when {
                continue;
            }
            let taken = cfg
                .presets
                .iter()
                .any(|q| q.name == new_name && q.name != p.name);
            let kept = if taken { p.name.as_str() } else { new_name };
            // Owned: the settings keep them, and the row the name it is known by.
            let kept = kept.to_string();
            engine.edit_preset(&row.saved, kept.clone(), when.to_string());
            row.saved = kept;
        }
        cx.notify();
    }

    /// The presets' card, under its title: a row per preset (its name's field and its removal,
    /// what it sets, its note's field), or one row that says what they are and saves the current
    /// choice while there is none.
    pub(super) fn render_presets(&self, cfg: &Config, cx: &mut Context<Self>) -> Div {
        // Copied: the one color the rows need (`Hsla` is `Copy`).
        let muted = cx.theme().text_muted;
        let model = self.model.read(cx);
        if cfg.presets.is_empty() {
            let save = Button::new("preset-save-current", presets::preset_save_current())
                .small()
                .icon(IconName::ListPlus)
                .on_click(cx.listener(|this, _, _, cx| {
                    let model = this.model.read(cx);
                    model.engine.save_preset(model.current.as_deref());
                    cx.notify();
                }));
            let row = rows::row(s::presets_none(), Some(presets::presets_empty()), save, cx);
            // Allocated: the card's one row, once per frame.
            return rows::card(
                Some(presets::presets_title()),
                vec![row.into_any_element()],
                cx,
            );
        }
        // Allocated: a row per preset, once per frame.
        let mut parts: Vec<AnyElement> = Vec::with_capacity(cfg.presets.len());
        for p in &cfg.presets {
            // Its fields by its name: between a change and the rows' follow-up, places may
            // differ.
            let Some(row) = self.presets.rows.iter().find(|r| r.saved == p.name) else {
                continue;
            };
            let line = presets::summary(p, &model.connectors, s::mode_label);
            // Allocated: the ids of its group and its button, once per drawing.
            let group = SharedString::from(format!("preset-{}", p.name));
            let id = SharedString::from(format!("preset-remove-{}", p.name));
            // Owned: the click names the preset it removes.
            let name = p.name.clone();
            let remove = IconButton::new(id, IconName::Trash, presets::preset_remove())
                .reveal_on_hover(group.clone())
                .on_click(cx.listener(move |_, _, _, cx| {
                    // Cloned: each click hands the event its own name.
                    cx.emit(SettingsEvent::RemovePreset(name.clone()));
                }));
            parts.push(
                div()
                    // A shared string: the group's id and its name for the hover (counts).
                    .id(group.clone())
                    .group(group)
                    .px(space::S4)
                    .py(space::S3)
                    .flex()
                    .flex_col()
                    .gap(space::S2)
                    .child(
                        // The name's field and its removal, on hover and on the keyboard's
                        // focus, on one line.
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            // A handle on the field (a count), drawn where it is placed.
                            .child(rows::field(row.name.clone(), cx).flex_1().min_w_0())
                            .child(remove),
                    )
                    // What it sets, when its name does not say it all.
                    .when(!line.is_empty(), |d| {
                        d.child(
                            // Flex: a line in a block is laid out at no width (`OneLine`).
                            div()
                                .flex()
                                .min_w_0()
                                .px(space::S3)
                                .text_scale(TextSize::Sm)
                                .text_color(muted)
                                .child(OneLine::new(line)),
                        )
                    })
                    // A handle on the field, as above.
                    .child(rows::field(row.when.clone(), cx))
                    .into_any_element(),
            );
        }
        rows::card(Some(presets::presets_title()), parts, cx)
    }
}
