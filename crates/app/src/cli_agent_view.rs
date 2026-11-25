//! A CLI's own subagent's thread, read only, in a dialog above the conversation
//! (`alpaa_engine::cli_agents`, `subchats::track::agents`): what it was asked, its replies, its
//! tool calls with the first line of what they gave back; live while it runs
//! (`Change::CliAgentEntry`), read from its file once it ended. No field: nothing is written to a
//! subagent. Escape or a press beside closes it; one at work in the background can be stopped
//! from its head (its background work, `stop_jobs`).

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use std::sync::Arc;

use alpaa_core::Kind;
use alpaa_engine::cli_agents::{CliAgent, Thread, ThreadEntry};
use alpaa_engine::subchats::track::agents as w;
use alpaa_ui::{ActiveTheme, Button, Markdown, OneLine, StyledExt, TextSize, radius, size, space};
use gpui::{
    AppContext, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, div, prelude::FluentBuilder, px,
};

use crate::actions::{PageDown, PageUp};
use crate::model::{Change, Model};

pub enum CliAgentEvent {
    Dismiss,
}

/// One entry as drawn: its words rendered once.
enum Shown {
    Task(Entity<Markdown>),
    Reply(Entity<Markdown>),
    /// A tool call, or the first line of what it gave back: one quiet line.
    Step(SharedString),
}

pub struct CliAgentView {
    model: Entity<Model>,
    id: String,
    call: String,
    shown: Vec<Shown>,
    /// The thread's entries drawn so far: what follows them is taken as it comes.
    count: usize,
    /// A read of the thread is on its way.
    reading: bool,
    /// The thread's length as the entries told while a read travels say it: longer than what
    /// the read brings, it is read again (an entry told after the read took its picture).
    told: usize,
    unreadable: bool,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _read: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<CliAgentEvent> for CliAgentView {}

/// How close to the end the body counts as at its end: it then follows what comes.
const AT_END: Pixels = px(4.);

impl CliAgentView {
    pub fn new(model: Entity<Model>, id: String, call: String, cx: &mut Context<Self>) -> Self {
        let subs = vec![cx.subscribe(&model, |this: &mut Self, _, change, cx| {
            this.on_change(change, cx)
        })];
        let mut view = CliAgentView {
            model,
            id,
            call,
            shown: Vec::new(),
            count: 0,
            reading: false,
            told: 0,
            unreadable: false,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            _read: None,
            _subs: subs,
        };
        view.read(cx);
        view
    }

    pub fn focus(&self, window: &mut Window) {
        window.focus(&self.focus);
    }

    /// The whole thread read again (on opening, or an entry missed on the way).
    fn read(&mut self, cx: &mut Context<Self>) {
        self.reading = true;
        self.told = 0;
        let read = self.model.read(cx).engine.cli_agent(&self.id, &self.call);
        self._read = Some(cx.spawn(async move |this, cx| {
            let thread = read.await;
            this.update(cx, |this, cx| this.took(thread, cx)).ok();
        }));
    }

    fn took(&mut self, thread: Option<Thread>, cx: &mut Context<Self>) {
        self.reading = false;
        let Some(thread) = thread else {
            self.unreadable = true;
            cx.notify();
            return;
        };
        self.shown.clear();
        self.count = 0;
        for entry in thread.entries {
            self.push(entry, cx);
        }
        if self.told > self.count {
            self.read(cx);
        }
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Page Up or Down: the body moves by most of its height.
    fn page(&mut self, down: bool, cx: &mut Context<Self>) {
        let step = self.scroll.bounds().size.height * 0.9;
        let max = self.scroll.max_offset().height;
        let mut at = self.scroll.offset();
        at.y = match down {
            true => (at.y - step).max(-max),
            false => (at.y + step).min(px(0.)),
        };
        self.scroll.set_offset(at);
        cx.notify();
    }

    fn push(&mut self, entry: ThreadEntry, cx: &mut Context<Self>) {
        self.count += 1;
        let shown = match entry.kind {
            Kind::User => Shown::Task(cx.new(|_| Markdown::new(entry.text))),
            Kind::Agent => Shown::Reply(cx.new(|_| Markdown::new(entry.text))),
            _ => {
                let line = entry.text.lines().find(|l| !l.trim().is_empty());
                // Owned: the step's line, drawn each frame without being made again.
                Shown::Step(SharedString::from(
                    line.unwrap_or_default().trim().to_string(),
                ))
            }
        };
        self.shown.push(shown);
    }

    fn on_change(&mut self, change: &Change, cx: &mut Context<Self>) {
        match change {
            Change::CliAgentEntry { id, call, n, entry }
                if *id == self.id && *call == self.call =>
            {
                if self.reading {
                    self.told = self.told.max(n + 1);
                    return;
                }
                if *n < self.count {
                    return;
                }
                if *n > self.count {
                    self.read(cx);
                    return;
                }
                let following = self.at_end();
                // Copied: the change is the model's, told to every view.
                self.push((**entry).clone(), cx);
                if following {
                    self.scroll.scroll_to_bottom();
                }
                cx.notify();
            }
            Change::Thread(id) if *id == self.id => cx.notify(),
            _ => {}
        }
    }

    fn at_end(&self) -> bool {
        let max = self.scroll.max_offset().height;
        -self.scroll.offset().y >= max - AT_END
    }

    /// Its row as the model has it now (its state moves while it runs).
    fn row<'a>(&self, model: &'a Model) -> Option<&'a CliAgent> {
        let t = model.threads.get(&self.id)?;
        t.agents.iter().find(|a| a.call == self.call)
    }
}

impl Render for CliAgentView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Shared: the theme (a count), read past the borrow of the app the listeners take.
        let theme = Arc::clone(cx.theme());
        let room = window.viewport_size().height - size::PALETTE_TOP - space::S8;
        let model = self.model.read(cx);
        let row = self.row(model);
        // Owned by the frame: the head's words, made plain once per drawing.
        let title = row.map_or_else(|| w::agent_untitled().to_string(), w::title);
        // Allocated: the state's words, once per drawing (they move while it runs).
        let state = row.map(w::state).unwrap_or_default();
        // Allocated: whose it is and that it is read only, once per drawing (its CLI's name in
        // them).
        let head = row.map_or_else(|| w::agent_read_only().to_string(), w::head);
        // Allocated: observed traffic is drawn only in this read-only dialog, with its model.
        let traffic = row.map(w::traffic).unwrap_or_default();
        // A subagent at work in the background: its background work, which stops it.
        let job = row
            .filter(|a| a.ended.is_none() && a.background)
            .and_then(|a| {
                let t = model.threads.get(&self.id)?;
                t.jobs
                    .iter()
                    .find(|j| j.agent.as_deref() == Some(a.call.as_str()))
            })
            // Owned: the button's click keeps the job it stops, a short id.
            .map(|j| j.id.clone());
        let stop = job.map(|job| {
            Button::new("agent-stop", w::agent_stop())
                .ghost()
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let engine = &this.model.read(cx).engine;
                    engine.stop_jobs(&this.id, Some(job.as_str()));
                }))
        });
        let faint = theme.text_faint;
        let body = div()
            .id("agent-body")
            .track_scroll(&self.scroll)
            .autoscroll(&self.scroll)
            .scrollbar("agent-body-bar", &self.scroll)
            .overflow_y_scroll()
            .flex_shrink()
            .min_h_0()
            .mt(space::S3)
            .mb(space::S4)
            .px(space::S4)
            .flex()
            .flex_col()
            .gap(space::S3)
            .when(!traffic.is_empty(), |d| {
                d.child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(faint)
                        .child(traffic),
                )
            })
            .when(self.unreadable, |d| {
                d.child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(faint)
                        .child(w::agent_unreadable()),
                )
            })
            .children(self.shown.iter().map(|s| {
                match s {
                    Shown::Task(md) => div()
                        .flex()
                        .flex_col()
                        .gap(space::S1)
                        .child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(faint)
                                .child(w::agent_task()),
                        )
                        // A share of the rendered task.
                        .child(md.clone())
                        .into_any_element(),
                    // A share of the rendered reply.
                    Shown::Reply(md) => div().child(md.clone()).into_any_element(),
                    Shown::Step(line) => div()
                        .text_scale(TextSize::Sm)
                        .text_color(faint)
                        // A share of the step's line.
                        .child(OneLine::new(line.clone()))
                        .into_any_element(),
                }
            }));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(size::PALETTE_TOP)
            .px(space::S4)
            .child(
                div()
                    .id("cli-agent")
                    .key_context("Overlay CliAgent")
                    .track_focus(&self.focus)
                    .on_action(cx.listener(|this, _: &PageUp, _, cx| this.page(false, cx)))
                    .on_action(cx.listener(|this, _: &PageDown, _, cx| this.page(true, cx)))
                    .w(size::PALETTE_WIDTH)
                    .max_w_full()
                    .max_h(size::PALETTE_HEIGHT.min(room))
                    .flex()
                    .flex_col()
                    .rounded(radius::LG)
                    .bg(theme.bg_raised)
                    .shadow(theme.floating_shadow())
                    .occlude()
                    .on_mouse_down_out(cx.listener(|_, e: &gpui::MouseDownEvent, _, cx| {
                        // A press on the notice is not one beside.
                        if !crate::clear::on_notice(e.position, cx) {
                            cx.emit(CliAgentEvent::Dismiss)
                        }
                    }))
                    // The notice keeps out of it while it has room (`crate::clear`).
                    .relative()
                    .child(crate::clear::keep_clear(true))
                    .child(
                        div()
                            .px(space::S4)
                            .pt(space::S3)
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(OneLine::new(SharedString::from(head))),
                    )
                    .child(
                        div()
                            .px(space::S4)
                            .pt(space::S2)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(space::S2)
                            .child(
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(space::S1)
                                    .child(
                                        div()
                                            .text_scale(TextSize::Md)
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme.text)
                                            .child(OneLine::new(SharedString::from(title))),
                                    )
                                    .child(
                                        div()
                                            .text_scale(TextSize::Sm)
                                            .text_color(faint)
                                            .child(OneLine::new(SharedString::from(state))),
                                    ),
                            )
                            .children(stop),
                    )
                    .child(body),
            )
    }
}
