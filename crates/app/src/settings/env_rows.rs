//! The environment variables of an account's CLI or of an agent, one row each (docs/CONNECTORS.md
//! §1.5): a name, a value, whether the screen hides that value, and removing it. A sensitive value
//! is hidden at rest and shown while its field has the focus; the file keeps it as typed
//! (AGENTS.md §3: no security theater, only what a screen shared or captured would show).

use std::collections::BTreeMap;

use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, StyledExt, TextArea, TextAreaEvent,
    TextSize, radius, space,
};
use gpui::{
    AppContext, Context, Div, Entity, Focusable, InteractiveElement, MouseButton, ParentElement,
    Styled, Subscription, Window, div, prelude::FluentBuilder,
};

use super::Settings;
use crate::strings as s;

/// One variable being edited.
struct Row {
    /// Stable across removals: the row's elements keep their ids.
    id: usize,
    name: Entity<TextArea>,
    value: Entity<TextArea>,
    sensitive: bool,
    _subs: [Subscription; 2],
}

/// The rows of an environment being edited.
#[derive(Default)]
pub(super) struct EnvRows {
    rows: Vec<Row>,
    next: usize,
}

impl EnvRows {
    /// The rows of `env`, those named in `sensitive` hidden; none when it is empty (one is a
    /// click away).
    pub(super) fn set(
        &mut self,
        env: &BTreeMap<String, String>,
        sensitive: &[String],
        window: &mut Window,
        cx: &mut Context<Settings>,
    ) {
        self.rows.clear();
        for (name, value) in env {
            let hidden = sensitive.iter().any(|n| n == name);
            self.push(name, value, hidden, window, cx);
        }
    }

    /// A new empty row, hidden by default (a variable added here is most often a key), its
    /// name's field focused.
    pub(super) fn add(&mut self, window: &mut Window, cx: &mut Context<Settings>) {
        self.push("", "", true, window, cx);
        if let Some(row) = self.rows.last() {
            row.name.read(cx).focus(window);
        }
    }

    fn push(
        &mut self,
        name: &str,
        value: &str,
        sensitive: bool,
        window: &mut Window,
        cx: &mut Context<Settings>,
    ) {
        let id = self.next;
        self.next += 1;
        let field = |placeholder: fn() -> &'static str,
                     text: &str,
                     window: &mut Window,
                     cx: &mut Context<Settings>| {
            // Owned: the field keeps its text.
            let text = text.to_string();
            cx.new(|cx| {
                let mut t = TextArea::new(window, cx)
                    .placeholder_fn(placeholder)
                    .max_lines(1)
                    .submit_on_enter(true);
                t.set_text(text, cx);
                t
            })
        };
        let name = field(s::env_name, name, window, cx);
        let value = field(s::env_value, value, window, cx);
        let cancel = |this: &mut Settings,
                      _: Entity<TextArea>,
                      ev: &TextAreaEvent,
                      cx: &mut Context<Settings>| match ev {
            TextAreaEvent::Cancel => this.close_instance(cx),
            TextAreaEvent::Submit => this.save_instance(cx),
            // What was said wrong is being fixed: its message goes.
            TextAreaEvent::Changed if this.instance.clear_error() => cx.notify(),
            _ => {}
        };
        let subs = [cx.subscribe(&name, cancel), cx.subscribe(&value, cancel)];
        self.rows.push(Row {
            id,
            name,
            value,
            sensitive,
            _subs: subs,
        });
    }

    fn toggle(&mut self, id: usize) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.id == id) {
            row.sensitive = !row.sensitive;
        }
    }

    fn remove(&mut self, id: usize) {
        self.rows.retain(|r| r.id != id);
    }

    /// The variables as typed, and the names whose value is hidden; None: a row has a value and
    /// no name (said, never dropped). A row left empty is dropped.
    pub(super) fn read(
        &self,
        cx: &Context<Settings>,
    ) -> Option<(BTreeMap<String, String>, Vec<String>)> {
        let mut env = BTreeMap::new();
        // Owned: the settings keep the names.
        let mut sensitive = Vec::new();
        for row in &self.rows {
            let name = row.name.read(cx).text().trim();
            let value = row.value.read(cx).text();
            if name.is_empty() {
                if value.trim().is_empty() {
                    continue;
                }
                return None;
            }
            // A name no system takes (a blank or `=` in it) is said, as one left out is.
            if name.contains(|c: char| c == '=' || c.is_whitespace()) {
                return None;
            }
            if row.sensitive {
                // Owned: the settings keep the name.
                sensitive.push(name.to_string());
            }
            // Owned: the settings keep the variable as typed.
            env.insert(name.to_string(), value.to_string());
        }
        Some((env, sensitive))
    }

    /// The rows, then the button that adds one. A hidden value shows while its field has the
    /// focus (`window`'s).
    pub(super) fn render(&self, window: &Window, cx: &mut Context<Settings>) -> Div {
        let theme = cx.theme().clone();
        let box_ = || {
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .px(space::S3)
                .py(space::S2)
                .rounded(radius::SM)
                .bg(theme.bg_app)
        };
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .child(
                div()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(s::env_title()),
            )
            .children(self.rows.iter().map(|row| {
                let id = row.id;
                let field = row.value.read(cx);
                // Shown while its field has the focus in the window in front: a window left
                // aside covers it again.
                let shown = field.focus_handle(cx).is_focused(window) && window.is_window_active();
                let hidden = row.sensitive && !shown && !field.is_empty();
                // Over the value while it is hidden: a click gives its field the focus, which
                // shows it (Tab reaches the field as well, the cover being no stop).
                // Shared: the cover's handler keeps the field's handle.
                let value = row.value.clone();
                let cover = hidden.then(|| {
                    div()
                        .id(("env-cover", id))
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .px(space::S3)
                        .rounded(radius::SM)
                        .bg(theme.bg_app)
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(s::env_hidden())
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            value.read(cx).focus(window);
                            // The settings page around would take the focus back on this click.
                            window.prevent_default();
                        })
                });
                let (lock, tip) = if row.sensitive {
                    (IconName::EyeOff, s::env_unhide())
                } else {
                    (IconName::Eye, s::env_hide())
                };
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    // The fields' handles, which the elements own (a frame's worth).
                    .child(box_().child(row.name.clone()))
                    .child(
                        box_()
                            .child(row.value.clone())
                            .when_some(cover, |d, cover| d.child(cover)),
                    )
                    .child(
                        IconButton::new(("env-lock", id), lock, tip).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.instance.env.toggle(id);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        IconButton::new(("env-remove", id), IconName::Trash, s::env_remove())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.instance.env.remove(id);
                                cx.notify();
                            })),
                    )
            }))
            .child(
                div().flex().child(
                    Button::new("env-add", s::env_add())
                        .variant(ButtonVariant::Ghost)
                        .small()
                        .icon(IconName::Plus)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.instance.env.add(window, cx);
                            cx.notify();
                        })),
                ),
            )
    }
}
