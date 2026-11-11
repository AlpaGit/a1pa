//! The models of a server being edited (docs/CONNECTORS.md §1.3): found by the field above them
//! (Enter opens the first found; a name none has is added, by Enter or its own button); each
//! with its images, tools and reasoning switched at once, and the
//! open one with its counts and efforts (saved by Enter in them, or with the server). A model
//! removed goes at once, and the notice can put it back (AGENTS.md §3).

use alpaa_engine::config::ServerModelSettings;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, StyledExt, TextArea, TextSize, space,
};
use gpui::{Context, Div, ElementId, Entity, ParentElement, SharedString, Styled, div};

use super::servers::{ServerPanel, count_of};
use super::{Settings, SettingsEvent};
use crate::strings as s;

/// The most model rows laid out at once: a hosted service lists hundreds, and the filter finds
/// the others.
const ROWS: usize = 50;

/// A model row's element, by the model's name: it stays the same while models come and go.
fn row_id(part: &'static str, model: &SharedString) -> ElementId {
    ElementId::NamedChild(Box::new(part.into()), model.clone())
}

/// Whether `name` holds `part` (lowercase), whatever its case; with no copy for a name in ASCII,
/// as model names are.
fn holds(name: &str, part: &str) -> bool {
    if part.is_empty() {
        return true;
    }
    if name.is_ascii() {
        return name
            .as_bytes()
            .windows(part.len())
            .any(|w| w.eq_ignore_ascii_case(part.as_bytes()));
    }
    name.to_lowercase().contains(part)
}

/// What a row shows of a model.
struct Row {
    id: SharedString,
    vision: bool,
    tools: bool,
    reasoning: bool,
}

impl Settings {
    /// Enter in the editor's model field: opens the model of that name, else the first one
    /// found; a name none holds is added.
    pub(super) fn submit_model_field(&mut self, cx: &mut Context<Self>) {
        let ServerPanel::Editing { id, model, .. } = &mut self.server_panel else {
            return;
        };
        let typed = self.server_fields.model.read(cx).text().trim();
        let filter = typed.to_lowercase();
        let config = self.model.read(cx).engine.config();
        let models = config
            .connector(id)
            .and_then(|c| c.server.as_ref())
            .map_or(&[][..], |s| s.models.as_slice());
        let found = models
            .iter()
            .find(|m| m.id == typed)
            .or_else(|| models.iter().find(|m| holds(&m.id, &filter)));
        let Some(found) = found else {
            self.add_model(cx);
            return;
        };
        // Owned: the page keeps the model it opened.
        *model = Some(found.id.clone());
        self.open_model_fields(cx);
        cx.notify();
    }

    /// Adds the model named in the editor's model field to the server, and opens it.
    pub(super) fn add_model(&mut self, cx: &mut Context<Self>) {
        let ServerPanel::Editing { id, model, .. } = &mut self.server_panel else {
            return;
        };
        // Owned: the name goes into the settings.
        let name = self.server_fields.model.read(cx).text().trim().to_string();
        if name.is_empty() {
            return;
        }
        let id = id.clone();
        *model = Some(name.clone());
        let engine = self.model.read(cx).engine.clone();
        engine.set_config(|cfg| {
            let Some(settings) = cfg
                .connectors
                .iter_mut()
                .find(|c| c.id == id)
                .and_then(|c| c.server.as_mut())
            else {
                return;
            };
            if !settings.models.iter().any(|m| m.id == name) {
                settings.models.push(ServerModelSettings {
                    id: name,
                    ..Default::default()
                });
            }
        });
        self.server_fields.model.update(cx, |t, cx| t.clear(cx));
        self.open_model_fields(cx);
        cx.notify();
    }

    /// Fills the open model's detail fields from its settings.
    pub(super) fn open_model_fields(&mut self, cx: &mut Context<Self>) {
        let ServerPanel::Editing {
            id,
            model: Some(model),
            ..
        } = &self.server_panel
        else {
            return;
        };
        // The settings themselves: a model just added is not in the connectors' views yet.
        let config = self.model.read(cx).engine.config();
        let Some(m) = config
            .connector(id)
            .and_then(|c| c.server.as_ref())
            .and_then(|s| s.models.iter().find(|m| &m.id == model))
        else {
            return;
        };
        let f = &self.server_fields;
        let num = |n: Option<u64>| n.map(|n| n.to_string()).unwrap_or_default();
        f.context.update(cx, |t, cx| t.set_text(num(m.context), cx));
        f.max_output
            .update(cx, |t, cx| t.set_text(num(m.max_output), cx));
        f.efforts
            .update(cx, |t, cx| t.set_text(m.efforts.join(", "), cx));
        f.speeds
            .update(cx, |t, cx| t.set_text(m.speeds.join(", "), cx));
    }

    /// Changes one model of the server being edited, at once.
    pub(super) fn change_model(
        &self,
        model: &str,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut ServerModelSettings),
    ) {
        let ServerPanel::Editing { id, .. } = &self.server_panel else {
            return;
        };
        let engine = self.model.read(cx).engine.clone();
        engine.set_config(|cfg| {
            if let Some(m) = cfg
                .connectors
                .iter_mut()
                .find(|c| &c.id == id)
                .and_then(|c| c.server.as_mut())
                .and_then(|s| s.models.iter_mut().find(|m| m.id == model))
            {
                f(m);
            }
        });
    }

    /// Saves the open model's counts and efforts as typed.
    pub(super) fn save_model_fields(&mut self, cx: &mut Context<Self>) {
        let ServerPanel::Editing {
            model: Some(model), ..
        } = &self.server_panel
        else {
            return;
        };
        let f = &self.server_fields;
        let context = count_of(f.context.read(cx).text());
        let max_output = count_of(f.max_output.read(cx).text());
        // Owned: the words go into the settings.
        let words = |field: &Entity<TextArea>| -> Vec<String> {
            field
                .read(cx)
                .text()
                .split([',', ' '])
                .map(str::trim)
                .filter(|e| !e.is_empty())
                .map(str::to_string)
                .collect()
        };
        let efforts = words(&f.efforts);
        let speeds = words(&f.speeds);
        // Copied: the change runs under the settings' lock, after this borrow of the page.
        let model = model.clone();
        self.change_model(&model, cx, |m| {
            m.context = context;
            m.max_output = max_output;
            m.efforts = efforts;
            m.speeds = speeds;
        });
    }

    /// The models of the server being edited, filtered by the model field (the first `ROWS`,
    /// then how many more there are); the open one shows its counts and efforts.
    pub(super) fn render_models(&self, id: &str, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let filter = self
            .server_fields
            .model
            .read(cx)
            .text()
            .trim()
            .to_lowercase();
        let (rows, total, more, named) = {
            let model = self.model.read(cx);
            let models = model
                .connectors
                .iter()
                .find(|c| c.config.id == id)
                .and_then(|c| c.config.server.as_ref())
                .map_or(&[][..], |s| s.models.as_slice());
            let typed = self.server_fields.model.read(cx).text().trim();
            let named = typed.is_empty() || models.iter().any(|m| m.id == typed);
            let mut found = models.iter().filter(|m| holds(&m.id, &filter));
            // Copied: the rows are laid out after this borrow of the views ends (`ROWS` at most).
            let rows: Vec<Row> = found
                .by_ref()
                .take(ROWS)
                .map(|m| Row {
                    id: m.id.clone().into(),
                    vision: m.vision.unwrap_or(false),
                    tools: m.tools.unwrap_or(true),
                    reasoning: m.reasoning.unwrap_or(!m.efforts.is_empty()),
                })
                .collect();
            (rows, models.len(), found.count(), named)
        };
        let open = match &self.server_panel {
            ServerPanel::Editing { model, .. } => model.as_deref(),
            _ => None,
        };
        let faint = |text: String| {
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .child(text)
        };
        let mut list = div().flex().flex_col().gap(space::S1).child(Self::labeled(
            s::server_add_model(),
            &self.server_fields.model,
            cx,
        ));
        if total == 0 {
            list = list.child(faint(s::server_no_models().to_string()));
        }
        // A name none of the models has: added in its own gesture, never by a filter's Enter
        // alone while it finds others.
        if !named {
            let typed = self.server_fields.model.read(cx).text().trim();
            let label = s::server_add_named().replace("{name}", typed);
            list = list.child(
                div().flex().child(
                    Button::new("server-add-model", label)
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .on_click(cx.listener(|this, _, _, cx| this.add_model(cx))),
                ),
            );
        }
        for m in rows {
            let is_open = open == Some(m.id.as_ref());
            let toggle = |part: &'static str,
                          label: &'static str,
                          on: bool,
                          which: fn(&mut ServerModelSettings) -> &mut Option<bool>,
                          cx: &mut Context<Self>| {
                // Shared: each toggle's handler names the model it changes.
                let name = m.id.clone();
                Button::new(row_id(part, &m.id), label)
                    .variant(if on {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    })
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_model(&name, cx, |m| *which(m) = Some(!on));
                        cx.notify();
                    }))
            };
            let row = div()
                .flex()
                .items_center()
                .gap(space::S2)
                .child({
                    let name = m.id.clone();
                    // Its own width, so its name lines up with the others' at the left.
                    Button::new(row_id("server-model", &m.id), m.id.clone())
                        .ghost()
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let ServerPanel::Editing { model, .. } = &mut this.server_panel {
                                *model =
                                    (model.as_deref() != Some(&*name)).then(|| name.to_string());
                            }
                            this.open_model_fields(cx);
                            cx.notify();
                        }))
                })
                .child(div().flex_1())
                .child(toggle(
                    "server-vision",
                    s::server_vision(),
                    m.vision,
                    |m| &mut m.vision,
                    cx,
                ))
                .child(toggle(
                    "server-tools",
                    s::server_tools(),
                    m.tools,
                    |m| &mut m.tools,
                    cx,
                ))
                .child(toggle(
                    "server-reasoning",
                    s::server_reasoning(),
                    m.reasoning,
                    |m| &mut m.reasoning,
                    cx,
                ))
                .child({
                    let name = m.id.clone();
                    IconButton::new(
                        row_id("server-remove-model", &m.id),
                        IconName::X,
                        s::server_remove_model(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_model(&name, cx);
                    }))
                });
            list = list.child(row);
            if is_open {
                let f = &self.server_fields;
                list = list.child(
                    div()
                        .flex()
                        .gap(space::S2)
                        .pl(space::S4)
                        .child(div().flex_1().child(Self::labeled(
                            s::server_context(),
                            &f.context,
                            cx,
                        )))
                        .child(div().flex_1().child(Self::labeled(
                            s::server_max_output(),
                            &f.max_output,
                            cx,
                        )))
                        .child(div().flex_1().child(Self::labeled(
                            s::server_efforts(),
                            &f.efforts,
                            cx,
                        )))
                        .child(div().flex_1().child(Self::labeled(
                            s::server_speeds(),
                            &f.speeds,
                            cx,
                        ))),
                );
            }
        }
        if more > 0 {
            list = list.child(faint(
                s::server_models_more().replace("{n}", &more.to_string()),
            ));
        }
        list
    }

    /// Removes a model of the server being edited: the window removes it at once, and its
    /// notice can put it back.
    pub(super) fn remove_model(&mut self, name: &str, cx: &mut Context<Self>) {
        let ServerPanel::Editing { id, model, .. } = &mut self.server_panel else {
            return;
        };
        if model.as_deref() == Some(name) {
            *model = None;
        }
        // Owned: the event outlives this borrow of the page.
        cx.emit(SettingsEvent::RemoveModel {
            connector: id.clone(),
            model: name.to_string(),
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::holds;

    #[test]
    fn a_model_is_found_by_any_part_of_its_name_in_any_case() {
        assert!(holds("Qwen/Qwen3-30B-A3B", "30b"));
        assert!(holds("Qwen/Qwen3-30B-A3B", ""));
        assert!(!holds("Qwen/Qwen3-30B-A3B", "llama"));
        assert!(!holds("ab", "abc"));
        assert!(holds("Modèle-Été", "été"));
        assert!(!holds("gpt-oss", "été"));
    }
}
