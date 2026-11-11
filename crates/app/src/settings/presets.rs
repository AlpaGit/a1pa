//! The user's presets in the settings (`alpaa_engine::presets`): each one with its name and its
//! note on when to use it, both edited in place and kept as typed, what it sets in one line,
//! and removing it (the notice can put it back). With none, one sentence says what they are and
//! one button saves the current choice.

use alpaa_engine::presets::{self, Preset};
use alpaa_ui::{
    ActiveTheme, Button, IconButton, IconName, OneLine, StyledExt, TextArea, TextAreaEvent,
    TextSize, radius, space,
};
use gpui::{
    AppContext, Context, Div, Entity, InteractiveElement, ParentElement, SharedString, Styled,
    Subscription, Task, Window, div, prelude::FluentBuilder,
};

use super::{Settings, SettingsEvent};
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

    /// The presets' section: each one's fields and what it sets, or one sentence and the button
    /// that saves the current choice while there is none.
    pub(super) fn render_presets(&self, cx: &mut Context<Self>) -> Div {
        // Cloned: the theme's colors, read past `cx`, lent to the listeners.
        let theme = cx.theme().clone();
        let model = self.model.read(cx);
        // Copied: the settings, read once for the section.
        let cfg = model.engine.config();
        let mut section = Self::section(presets::presets_title(), cx);
        if cfg.presets.is_empty() {
            return section
                .child(
                    super::wrapping(presets::presets_empty())
                        .text_scale(TextSize::Md)
                        .text_color(theme.text_muted),
                )
                .child(
                    div().flex().child(
                        Button::new("preset-save-current", presets::preset_save_current())
                            .ghost()
                            .small()
                            .icon(IconName::ListPlus)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let model = this.model.read(cx);
                                model.engine.save_preset(model.current.as_deref());
                                cx.notify();
                            })),
                    ),
                );
        }
        let mut first = true;
        for (row, p) in self.presets.rows.iter().zip(&cfg.presets) {
            let line = presets::summary(p, &model.connectors, s::mode_label);
            // Allocated: the ids of its group and its button, once per drawing.
            let group = SharedString::from(format!("preset-{}", p.name));
            let id = SharedString::from(format!("preset-remove-{}", p.name));
            // Owned: the click names the preset it removes.
            let name = p.name.clone();
            // Apart from the one before by room alone.
            section = section.child(
                // The name in a box that is a flex row (in a block, the field took the width of
                // its words), its removal after it on hover and on the keyboard's focus.
                div()
                    .id(group.clone())
                    .group(group.clone())
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .when(!first, |d| d.mt(space::S4))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .px(space::S3)
                            .py(space::S2)
                            .rounded(radius::SM)
                            .bg(theme.bg_surface)
                            .child(row.name.clone()),
                    )
                    .child(
                        IconButton::new(id, IconName::Trash, presets::preset_remove())
                            .reveal_on_hover(group)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                // Cloned: each click hands the event its own name.
                                cx.emit(SettingsEvent::RemovePreset(name.clone()));
                            })),
                    ),
            );
            // What it sets, when its name does not say it all.
            if !line.is_empty() {
                section = section.child(
                    // Flex: a line in a block is laid out at no width (`OneLine`).
                    div()
                        .flex()
                        .min_w_0()
                        .px(space::S3)
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(OneLine::new(line)),
                );
            }
            section = section.child(
                div()
                    .flex()
                    .px(space::S3)
                    .py(space::S2)
                    .rounded(radius::SM)
                    .bg(theme.bg_surface)
                    .child(row.when.clone()),
            );
            first = false;
        }
        section
    }
}
