//! The agents' processes (`alpaa_engine::machine`), for the user only: each conversation with a
//! process its agents started, as a tree, with the memory each holds and its share of a
//! processor; the machine's memory in use; "Stop the processes" for each conversation. Read again
//! every 2 s while the page shows and the window is not hidden, never otherwise: nothing runs
//! while nobody looks.

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use alpaa_engine::machine::{Machine, Ran, said};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, OneLine, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Task, Window, div, prelude::FluentBuilder,
};

use crate::model::{Change, Model};
use crate::strings as s;

impl Model {
    /// The machine's memory in use, as read now: the line under the composer follows when what
    /// it says changes (nothing below `PRESSED`).
    pub fn set_load(&mut self, load: Option<u8>, cx: &mut Context<Model>) {
        let said = |l: Option<u8>| l.filter(|l| *l >= alpaa_engine::machine::PRESSED);
        let changed = said(load) != said(self.load);
        self.load = load;
        if changed {
            cx.emit(Change::Load);
        }
    }
}

/// How often the page reads the processes again while it shows.
const EVERY: Duration = Duration::from_secs(2);

pub struct MachineView {
    model: Entity<Model>,
    /// The page's scroll, for the middle button's autoscroll.
    /// Allocated once with the view (an `Rc` the area and autoscroll share): one made at each
    /// drawing would be another each frame.
    scroll: gpui::ScrollHandle,
    /// The last read; None: none since the page showed.
    read: Option<Machine>,
    /// The conversations whose processes the user stopped, shown faded with their button off
    /// until a read no longer has them (or a second read still does: a new turn started them
    /// again), with the reads seen since: nothing moves under the pointer, and a second click
    /// never reaches the next conversation's button.
    ending: HashMap<String, u8>,
    /// The reads while the page shows; dropped when it goes, which stops them.
    _reads: Option<Task<()>>,
}

impl MachineView {
    pub fn new(model: Entity<Model>) -> Self {
        MachineView {
            model,
            scroll: gpui::ScrollHandle::new(),
            read: None,
            ending: HashMap::new(),
            _reads: None,
        }
    }

    /// The page shows (reads start, the first at once) or goes (they stop, the last read goes:
    /// what shows next is read then). Called as the page changes, however it does.
    pub fn shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if !shown {
            self._reads = None;
            self.read = None;
            self.ending.clear();
            // Shown again, the page starts at its top.
            self.scroll.set_offset(gpui::Point::default());
            return;
        }
        if self._reads.is_some() {
            return;
        }
        // Shared with the task: the engine reads on its own runtime.
        let engine = Arc::clone(&self.model.read(cx).engine);
        self._reads = Some(cx.spawn(async move |this, cx| {
            loop {
                // The window hidden, a1pa working behind it: nobody looks.
                if !crate::background::away() {
                    let read = engine.machine().await;
                    let kept = this.update(cx, |this, cx| {
                        alpaa_engine::machine::still_ending(&mut this.ending, &read);
                        this.read = Some(read);
                        cx.notify();
                    });
                    if kept.is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(EVERY).await;
            }
        }));
        cx.notify();
    }

    /// Conversation `id`'s processes stopped: its block fades at once, its button off, until a
    /// read no longer shows it.
    fn end(&mut self, id: &str, cx: &mut Context<Self>) {
        // Owned: kept until a read no longer has it.
        if self.ending.contains_key(id) {
            return;
        }
        self.ending.insert(id.to_string(), 0);
        self.model.read(cx).engine.end_processes(id);
        cx.notify();
    }

    /// A conversation's block: its title and what its processes hold, its gesture, its tree;
    /// faded while it ends.
    fn block(&self, ran: &Ran, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let ending = self.ending.contains_key(&ran.id);
        // Four colors, copied out of the theme: no copy of the theme itself; all faint while
        // the conversation's processes end.
        let (text, muted, faint, surface) = {
            let t = cx.theme();
            match ending {
                true => (t.text_faint, t.text_faint, t.text_faint, t.bg_surface),
                false => (t.text, t.text_muted, t.text_faint, t.bg_surface),
            }
        };
        // Copied: the title is drawn past the model's borrow.
        let title = self
            .model
            .read(cx)
            .meta(&ran.id)
            .map(|m| m.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| s::untitled().to_string());
        // Copied: the button's listener outlives this drawing.
        let id = ran.id.clone();
        let head = div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_scale(TextSize::Md)
                            .text_color(text)
                            .child(OneLine::new(title)),
                    )
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(muted)
                            // Allocated: the head's words, once a drawing.
                            .child(said::count(ran.procs.len(), ran.memory())),
                    ),
            )
            .child(
                Button::new(
                    // Allocated: the button's id, stable by its conversation, once a drawing.
                    SharedString::from(format!("end-processes-{}", ran.id)),
                    said::end(),
                )
                .variant(ButtonVariant::Secondary)
                .small()
                .disabled(ending)
                .on_click(cx.listener(move |this, _, _, cx| this.end(&id, cx))),
            );
        let rows = ran.tree().into_iter().map(|(depth, p)| {
            div()
                .flex()
                .items_center()
                .gap(space::S3)
                .min_h(size::CONTROL_SM)
                .pl(space::S4 * depth.min(6) as f32)
                .text_scale(TextSize::Sm)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(text)
                        // Owned: the name is drawn as text (a short word).
                        .child(OneLine::new(p.name.clone())),
                )
                .child(
                    div()
                        .flex_none()
                        .w(size::TABLE_CELL_MIN)
                        .flex()
                        .justify_end()
                        .text_color(muted)
                        // Allocated: the row's numbers in words, once a drawing.
                        .child(alpaa_engine::tally::said::bytes(p.memory)),
                )
                .child(
                    div()
                        .flex_none()
                        .w(space::S16)
                        .flex()
                        .justify_end()
                        .text_color(faint)
                        .child(said::cpu_of(p.cpu)),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .px(space::S4)
            .py(space::S3)
            .rounded(radius::MD)
            .bg(surface)
            .child(head)
            .child(div().flex().flex_col().children(rows))
    }
}

impl Render for MachineView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Two colors, copied out of the theme: no copy of the theme itself.
        let (text, muted) = {
            let t = cx.theme();
            (t.text, t.text_muted)
        };
        let load = said::load_line(self.read.as_ref().and_then(|m| m.load));
        // Taken out for the drawing, put back after: the blocks borrow the page's model.
        let read = self.read.take();
        let body: Vec<gpui::AnyElement> = match &read {
            None => vec![
                div()
                    .text_scale(TextSize::Md)
                    .text_color(muted)
                    .child(said::reading())
                    .into_any_element(),
            ],
            Some(m) if m.conversations.is_empty() => vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        div()
                            .text_scale(TextSize::Md)
                            .text_color(text)
                            .child(said::none()),
                    )
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(muted)
                            .child(said::none_hint()),
                    )
                    .into_any_element(),
            ],
            // Allocated: one block a conversation, once a drawing.
            Some(m) => m
                .conversations
                .iter()
                .map(|r| self.block(r, cx).into_any_element())
                .collect(),
        };
        self.read = read;
        div()
            .id("machine")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .autoscroll(&self.scroll)
            .scrollbar("machine-bar", &self.scroll)
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .px(space::S6)
                    .py(space::S8)
                    .child(
                        div()
                            .w_full()
                            .max_w(size::PAGE_NARROW)
                            .flex()
                            .flex_col()
                            .gap(space::S3)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(space::S1)
                                    .pb(space::S3)
                                    .child(
                                        div()
                                            .text_scale(TextSize::Xl)
                                            .text_color(text)
                                            .child(said::title()),
                                    )
                                    .when_some(load, |d, load| {
                                        d.child(
                                            div()
                                                .text_scale(TextSize::Sm)
                                                .text_color(muted)
                                                .child(load),
                                        )
                                    }),
                            )
                            .children(body),
                    ),
            )
    }
}
