//! The meter's card: the machine's logical processors, its memory used and total, and what
//! a1pa's agents take of both (`alpaa_engine::machine`), read only while the card shows. Beside
//! the list, over the thread, as the cards of its rows; it takes neither the pointer nor the
//! focus.

use std::sync::Arc;
use std::time::Duration;

use alpaa_engine::Engine;
use alpaa_engine::machine::Machine;
use alpaa_engine::machine::meter::{Of, processors};
use alpaa_ui::theme::text_scale;
use alpaa_ui::{ActiveTheme, StyledExt, TextSize, radius, size, space};
use gpui::{
    Context, Corner, IntoElement, ParentElement, SharedString, Styled, Task, anchored, deferred,
    div,
};

use super::MachineMeter;
use crate::strings as s;

/// How often the agents' processes are read again while the card shows: as their page does.
const EVERY: Duration = Duration::from_secs(2);

/// What the agents' processes take together.
// Copy: two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Agents {
    /// In percent of all the machine's processors; None: the first look, which has no share.
    processor: Option<u32>,
    /// In bytes.
    memory: u64,
}

impl Agents {
    fn of(read: &Machine, processors: Option<usize>) -> Agents {
        let procs = || read.conversations.iter().flat_map(|c| &c.procs);
        // Each share is of one processor. Nothing running takes nothing, known at once.
        let share = procs()
            .filter_map(|p| p.cpu)
            .reduce(|a, b| a.saturating_add(b))
            .or(procs().next().is_none().then_some(0));
        let count = processors.and_then(|n| u32::try_from(n).ok());
        Agents {
            processor: share.zip(count).map(|(share, n)| share / n.max(1)),
            memory: procs().map(|p| p.memory).sum(),
        }
    }
}

#[derive(Default)]
pub(super) struct Card {
    shown: bool,
    agents: Option<Agents>,
    /// The wait before it shows, then its reads; dropped with it.
    task: Option<Task<()>>,
}

impl Card {
    /// Shows it `after` a wait; nothing if it shows or waits already.
    pub(super) fn open(
        &mut self,
        engine: Arc<Engine>,
        after: Duration,
        cx: &mut Context<MachineMeter>,
    ) {
        if self.task.is_some() {
            return;
        }
        self.task = Some(cx.spawn(async move |this, cx| {
            if !after.is_zero() {
                cx.background_executor().timer(after).await;
            }
            let shown = this.update(cx, |this, cx| {
                this.card.shown = true;
                cx.notify();
            });
            if shown.is_err() {
                return;
            }
            loop {
                let read = engine.machine().await;
                let kept = this.update(cx, |this, cx| {
                    let agents = Some(Agents::of(&read, processors()));
                    if this.card.agents != agents {
                        this.card.agents = agents;
                        cx.notify();
                    }
                });
                if kept.is_err() {
                    return;
                }
                cx.background_executor().timer(EVERY).await;
            }
        }));
    }

    /// It goes, its reads with it; whether it was drawn.
    pub(super) fn close(&mut self) -> bool {
        std::mem::take(self).shown
    }
}

impl MachineMeter {
    pub(super) fn render_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.card.shown {
            return None;
        }
        let theme = cx.theme();
        let row = |scale: TextSize, name: &'static str, value: SharedString| {
            div()
                .flex()
                .justify_between()
                .gap(space::S4)
                .text_scale(scale)
                .child(name)
                .child(value)
        };
        let head = |name, value| row(TextSize::Md, name, value).text_color(theme.text);
        let line = |name, value| row(TextSize::Xs, name, value).text_color(theme.text_muted);
        // Allocated below: the card's words, a few short ones, only while it shows.
        let unread = || SharedString::new_static(s::meter_unread());
        let agents = self.card.agents;
        let processor = div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(head(
                match self.meter.pressed(Of::Processor) {
                    true => s::meter_processor_pressed(),
                    false => s::meter_processor(),
                },
                // Shared: the foot's own words.
                self.processor.words.clone(),
            ))
            .children(processors().map(|n| line(s::meter_cores(), n.to_string().into())))
            .child(line(
                s::meter_agents(),
                agents
                    .and_then(|a| a.processor)
                    .map_or_else(unread, |p| s::percent(p).into()),
            ));
        let memory = div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(head(
                match self.meter.pressed(Of::Memory) {
                    true => s::meter_memory_pressed(),
                    false => s::meter_memory(),
                },
                self.memory.words.clone(),
            ))
            .children(
                self.meter
                    .memory()
                    .map(|m| line(s::meter_used(), s::used_of(m.used, m.total).into())),
            )
            .child(line(
                s::meter_agents(),
                agents.map_or_else(unread, |a| s::memory_size(a.memory).into()),
            ));
        let card = div()
            // As wide as its words at the text size the user picked.
            .w(size::MENU_WIDTH * (text_scale() as f32 / 100.))
            .p(space::S3)
            .flex()
            .flex_col()
            .gap(space::S3)
            .rounded(radius::LG)
            .bg(theme.bg_raised)
            .shadow(theme.floating_shadow())
            .child(processor)
            .child(memory)
            .child(
                div()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_muted)
                    .child(s::meter_opens()),
            );
        Some(
            div().absolute().bottom_0().left_full().child(
                deferred(
                    anchored()
                        .anchor(Corner::BottomLeft)
                        .snap_to_window_with_margin(space::S2)
                        .child(div().pl(space::S2).child(card)),
                )
                .with_priority(1),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use alpaa_engine::machine::{Proc, Ran};

    use super::*;

    /// The agents' share is of the whole machine: their processes' together, over its
    /// processors; not known at the first look, nothing when none runs.
    #[test]
    fn the_agents_share_is_of_the_whole_machine() {
        let proc = |pid, cpu| Proc {
            pid,
            parent: 0,
            name: String::new(),
            memory: 100,
            cpu,
        };
        let ran = |id: &str, procs| Ran {
            id: id.into(),
            procs,
        };
        let mut read = Machine::default();
        let of = |read: &Machine| {
            let a = Agents::of(read, Some(8));
            (a.processor, a.memory)
        };
        assert_eq!(of(&read), (Some(0), 0));
        read.conversations = vec![ran("a", vec![proc(1, None)])];
        assert_eq!(of(&read), (None, 100));
        read.conversations = vec![
            ran("a", vec![proc(1, Some(300)), proc(2, None)]),
            ran("b", vec![proc(3, Some(100))]),
        ];
        assert_eq!(of(&read), (Some(50), 300));
    }
}
