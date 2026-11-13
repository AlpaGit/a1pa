//! The ready-made agents in the settings (`alpaa_engine::ready`), a card of the Agents section:
//! one row each, its name, its note under it, and on its right what it takes now ("Automatic:
//! Haiku 5.5", the model fixed, hidden from the agents). A row opens in place for its model, its
//! effort, its mode, its note, whether the agents see it, and "Back to default" once it changed
//! (the notice can undo it). Nothing is written while none changed (`Engine::set_ready_agent`).

use alpaa_engine::config::Config;
use alpaa_engine::ready::{self, Agent, Changed, said};
use alpaa_engine::setting_list::Setting;
use alpaa_ui::{
    ActiveTheme, Button, IconName, OneLine, StyledExt, Switch, TextArea, TextAreaEvent, TextSize,
    space,
};
use gpui::{
    AnyElement, App, AppContext, Context, Div, Entity, Focusable, IntoElement, ParentElement,
    SharedString, Styled, Subscription, Task, Window, div,
};

use super::{Settings, SettingsEvent, rows};
use menus::{effort_menu, mode_menu, model_menu, taken_now};

mod menus;

/// How long typing rests before a note is kept, as for the presets' notes.
const REST: std::time::Duration = std::time::Duration::from_millis(600);

/// The agent opened in place, and its note's field.
struct Open {
    agent: Agent,
    note: Entity<TextArea>,
    _sub: Subscription,
}

/// The ready-made agents' card: the one opened, and the note being typed.
#[derive(Default)]
pub(super) struct ReadyRows {
    open: Option<Open>,
    save: Option<Task<()>>,
}

impl Settings {
    /// Opens `agent`'s row in place, as the palette asks: one already open stays so.
    pub(crate) fn show_ready(&mut self, agent: Agent, window: &mut Window, cx: &mut Context<Self>) {
        if self.ready.open.as_ref().is_none_or(|o| o.agent != agent) {
            self.open_ready(agent, window, cx);
        }
    }

    /// Opens `agent`'s row in place (opened, closes it); its note's field holds what the user
    /// wrote, a1pa's note its placeholder.
    fn open_ready(&mut self, agent: Agent, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_note_now(cx);
        let was = self.ready.open.take();
        if was.is_some_and(|o| o.agent == agent) {
            cx.notify();
            return;
        }
        let cfg = self.model.read(cx).engine.config();
        // Owned: the field keeps its text.
        let text = ready::changed(&cfg, agent)
            .and_then(|c| c.when.clone())
            .unwrap_or_default();
        let note = cx.new(|cx| {
            let mut t = TextArea::new(window, cx)
                .placeholder_fn(note_of(agent))
                .max_lines(3)
                .text_size(TextSize::Md);
            t.set_text(text, cx);
            t
        });
        let sub = cx.subscribe(&note, |this: &mut Settings, _, ev: &TextAreaEvent, cx| {
            if matches!(ev, TextAreaEvent::Changed) {
                this.keep_note(cx);
            }
        });
        self.ready.open = Some(Open {
            agent,
            note,
            _sub: sub,
        });
        self.reveal_row();
        cx.notify();
    }

    /// Follows the settings (a change from another interface, an undo): the opened note's field
    /// takes the note kept, unless it is being typed in.
    pub(super) fn sync_ready(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(open) = &self.ready.open else {
            return;
        };
        if self.ready.save.is_some() || open.note.focus_handle(cx).is_focused(window) {
            return;
        }
        let cfg = self.model.read(cx).engine.config();
        let kept = ready::changed(&cfg, open.agent)
            .and_then(|c| c.when.as_deref())
            .unwrap_or_default()
            .trim();
        if open.note.read(cx).text().trim() != kept {
            // Owned: the field keeps its text.
            let kept = kept.to_string();
            open.note.update(cx, |t, cx| t.set_text(kept, cx));
        }
    }

    fn keep_note(&mut self, cx: &mut Context<Self>) {
        self.ready.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| this.keep_note_now(cx));
        }));
    }

    /// Keeps the opened note now: left empty, a1pa's again.
    fn keep_note_now(&mut self, cx: &mut Context<Self>) {
        self.ready.save = None;
        let Some(open) = &self.ready.open else {
            return;
        };
        let typed = open.note.read(cx).text().trim();
        // Owned: the settings keep the note.
        let when = (!typed.is_empty()).then(|| typed.to_string());
        let agent = open.agent;
        change(self, agent, cx, |c| c.when = when);
    }

    /// The card, under its title, and what its agents are under it.
    pub(super) fn render_ready(&self, cfg: &Config, cx: &mut Context<Self>) -> Div {
        let opened = self.ready.open.as_ref().map(|o| o.agent);
        // Allocated: the card's rows, a handful per frame.
        let mut parts: Vec<AnyElement> = Vec::with_capacity(Agent::ALL.len() + 1);
        for agent in Agent::ALL {
            let row = self.ready_row(cfg, agent, opened == Some(agent), cx);
            // The first row is the one the palette brings into view.
            let row = match agent == Agent::ALL[0] {
                true => self.tagged(Setting::ReadyAgents, row),
                false => row,
            };
            parts.push(row.into_any_element());
            if let Some(open) = self.ready.open.as_ref().filter(|o| o.agent == agent) {
                parts.push(self.ready_open(cfg, open, cx).into_any_element());
            }
        }
        rows::card(Some(said::ready_title()), parts, cx).child(rows::note(said::ready_about(), cx))
    }

    /// An agent's row: its name, its note, and what it takes now, which opens it.
    fn ready_row(&self, cfg: &Config, agent: Agent, open: bool, cx: &mut Context<Self>) -> Div {
        let views = &self.model.read(cx).connectors;
        let value = taken_now(cfg, agent, views);
        let chevron = match open {
            true => IconName::ChevronUp,
            false => IconName::ChevronDown,
        };
        // Allocated: the button's id, once per drawing.
        let id = SharedString::from(format!("ready-{}", agent.name()));
        let toggle = Button::new(id, value)
            .ghost()
            .small()
            .trail(Some(chevron))
            .on_click(cx.listener(move |this, _, window, cx| this.open_ready(agent, window, cx)));
        let hint: SharedString = match ready::changed(cfg, agent).and_then(|c| c.when.as_deref()) {
            // Owned: the user's own words, drawn this frame.
            Some(when) if !when.trim().is_empty() => when.trim().to_string().into(),
            _ => said::note(agent).into(),
        };
        rows::row_owned(said::name(agent).into(), Some(hint), toggle, cx)
    }

    /// An agent opened: its model, its effort where the model takes one, its mode, its note,
    /// whether the agents see it, and its way back to a1pa's.
    fn ready_open(&self, cfg: &Config, open: &Open, cx: &mut Context<Self>) -> Div {
        let agent = open.agent;
        let muted = cx.theme().text_muted;
        let views = &self.model.read(cx).connectors;
        let set = ready::changed(cfg, agent);
        let now = ready::for_new(cfg, agent, views);
        let weak = cx.entity().downgrade();
        let line = |label: &'static str, control: AnyElement| {
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(space::S4)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .text_scale(TextSize::Sm)
                        .text_color(muted)
                        .child(OneLine::new(label)),
                )
                .child(div().flex_none().child(control))
        };
        // Allocated: the opened lines, a handful per frame.
        let mut lines: Vec<AnyElement> = Vec::with_capacity(6);
        let model = model_menu(
            agent,
            set,
            now.as_ref().map(|(p, _)| p),
            views,
            weak.clone(),
        );
        lines.push(line(said::field_model(), model.into_any_element()).into_any_element());
        if let Some(effort) = now
            .as_ref()
            .and_then(|(p, _)| effort_menu(agent, set, p, views, weak.clone()))
        {
            lines.push(line(said::field_effort(), effort.into_any_element()).into_any_element());
        }
        let mode = mode_menu(agent, set, weak.clone());
        lines.push(line(said::field_mode(), mode.into_any_element()).into_any_element());
        lines.push(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(space::S1)
                .child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(muted)
                        .child(said::field_when()),
                )
                // A handle on the field (a count), drawn where it is placed.
                .child(rows::field(open.note.clone(), cx))
                .into_any_element(),
        );
        let shown = ready::shown(cfg, agent);
        // Allocated: the switch's id, once per drawing.
        let offered = Switch::new(
            SharedString::from(format!("ready-offered-{}", agent.name())),
            shown,
        )
        .on_toggle({
            // A weak handle per control (a count).
            let weak = weak.clone();
            move |on, _, cx| {
                let on = *on;
                let _ = weak.update(cx, |this, cx| change(this, agent, cx, |c| c.hidden = !on));
            }
        });
        lines.push(line(said::field_offered(), offered.into_any_element()).into_any_element());
        // Always there, live once something this version reads changed: going back takes
        // nothing from under the pointer.
        let changed = set.is_some_and(Changed::known);
        // Allocated: the button's id, once per drawing.
        let id = SharedString::from(format!("ready-back-{}", agent.name()));
        let back = Button::new(id, said::back_default())
            .ghost()
            .small()
            .icon(IconName::Undo)
            .disabled(!changed)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::ReadyBack(agent))));
        lines.push(div().flex().child(back).into_any_element());
        // Measured: opened low on the page, it is brought into view (`reveal_row`).
        let opened = rows::under(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(space::S3)
                .children(lines),
        );
        rows::measured(opened, &self.open_bounds)
    }
}

/// Changes what the user set of `agent` with `f`, written at once.
fn change(this: &Settings, agent: Agent, cx: &App, f: impl FnOnce(&mut Changed)) {
    let engine = &this.model.read(cx).engine;
    // Copied: the settings, once per change the user makes.
    let cfg = engine.config();
    // Copied: what the user changed of it, changed again and handed to the settings.
    let mut c = ready::changed(&cfg, agent)
        .cloned()
        .unwrap_or_else(|| Changed {
            // Owned: the settings keep its name.
            name: agent.name().to_string(),
            ..Default::default()
        });
    f(&mut c);
    engine.set_ready_agent(c);
}

/// a1pa's note of `agent`, as its field's placeholder.
fn note_of(agent: Agent) -> fn() -> &'static str {
    match agent {
        Agent::Explorer => said::note_explorer,
        Agent::Planner => said::note_planner,
        Agent::Reviewer => said::note_reviewer,
        Agent::Worker => said::note_worker,
    }
}
