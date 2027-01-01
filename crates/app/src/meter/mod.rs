//! The machine at the foot of the list, right above its icons: the processors and the memory in
//! use (`alpaa_engine::machine::meter`), each a small live curve of the last two minutes under
//! its name and its figure. For the user only, never told to an agent. A click opens the agents'
//! processes; the pointer or the keyboard's focus shows a card with the rest (`card`).
//!
//! It is always there, so what it costs is counted. GPUI 0.2.2 draws the whole window again for
//! any change in it, however small its view: a sample is drawn in one frame, and slides in by
//! about a pixel of the theme at a time, two frames at the list's own width, four at most (one
//! while the window is not in front, or with reduced motion). Those frames fall on the app's one pulse clock (`motion`), so they
//! are the ones the marks of a conversation at work already draw. Nothing is read nor drawn
//! while the window is minimized or hidden, the list folded, the settings in its place, or the
//! user hid it: no timer runs then.

mod card;
mod curve;

use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_engine::machine::meter::{self, Counters, Meter, Of};
use alpaa_ui::{ActiveTheme, StyledExt, TextSize, focus_visible, motion, radius, space};
use gpui::{
    AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, div, prelude::FluentBuilder,
};

use crate::actions::OpenMachine;
use crate::model::Model;
use crate::strings as s;
use curve::Curve;

/// A sample every so many steps of the pulse's clock: 1.8 s. Twelve: a sample slides in one,
/// two, three or four frames, evenly.
const STEPS: u32 = 12;
/// The most frames a sample slides in.
const FRAMES: u32 = 4;
/// The first share of the processors is measured over this many steps: it does not wait for a
/// whole sample's time.
const FIRST: u32 = 2;
/// How long the pointer stays before the card shows: as the list's cards.
const CARD_AFTER: Duration = Duration::from_millis(500);

/// What the window says of the meter's place.
// Copy: three flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// It is drawn: the list shows, and the user did not hide it.
    pub drawn: bool,
    /// The window is in front: the curve slides.
    pub front: bool,
    /// The page a click opens shows.
    pub open: bool,
}

/// A figure and its words, made again only when it changes.
#[derive(Default)]
struct Figure {
    percent: Option<u8>,
    words: SharedString,
}

impl Figure {
    fn follow(&mut self, percent: Option<u8>) {
        if self.percent != percent {
            self.percent = percent;
            self.words =
                percent.map_or_else(SharedString::default, |p| s::percent(p.into()).into());
        }
    }
}

pub struct MachineMeter {
    model: Entity<Model>,
    meter: Meter,
    processor: Figure,
    memory: Figure,
    /// The latest sample slides in: the frames it has had, of how many.
    frame: u32,
    frames: u32,
    /// The frames a sample may slide in, a pixel of the theme each, as last painted: written by
    /// the drawing, which knows its width, read when the next sample comes.
    hops: Cell<u32>,
    shown: Shown,
    /// The window's first frame is on its way (`first`).
    begun: bool,
    /// The window is out of sight: nothing runs until it says it is back.
    away: bool,
    focus: FocusHandle,
    card: card::Card,
    /// The samples, while there is something to draw; dropped, they stop.
    _run: Option<Task<()>>,
    _subs: [Subscription; 2],
}

impl MachineMeter {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let subs = [
            // Reached with the keyboard: what the pointer's stay shows, at once.
            cx.on_focus(&focus, window, |this: &mut Self, _, cx| {
                if focus_visible(cx) {
                    this.open_card(Duration::ZERO, cx);
                }
            }),
            cx.on_blur(&focus, window, |this: &mut Self, _, cx| this.close_card(cx)),
        ];
        MachineMeter {
            model,
            meter: Meter::new(motion::pulse_steps(STEPS)),
            processor: Figure::default(),
            memory: Figure::default(),
            frame: 1,
            frames: 1,
            hops: Cell::new(1),
            shown: Shown::default(),
            begun: false,
            away: true,
            focus,
            card: card::Card::default(),
            _run: None,
            _subs: subs,
        }
    }

    /// The window changed: called at each of its changes, it only acts on what is new.
    pub fn follow(&mut self, shown: Shown, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        if shown.drawn {
            self.start(cx);
        } else {
            self._run = None;
            self.close_card(cx);
        }
    }

    /// The window's first frame is on its way: the samples start.
    pub fn first(&mut self, cx: &mut Context<Self>) {
        self.meter.play_past();
        self.begun = true;
        self.back(cx);
    }

    /// The window may be in sight again (it is in front, it changed size): the samples go on.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        // Told before the first frame too: nothing starts before it (AGENTS.md §8).
        if !self.begun {
            return;
        }
        self.away = false;
        self.start(cx);
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self._run.is_some() || self.away || !self.shown.drawn {
            return;
        }
        self._run = Some(cx.spawn(async move |this, cx| {
            loop {
                if !cx.update(crate::screen::any_shown).unwrap_or(false) {
                    let _ = this.update(cx, |this, _| {
                        this.away = true;
                        this._run = None;
                    });
                    return;
                }
                let read = cx.background_spawn(async { meter::read() }).await;
                let Ok(frames) = this.update(cx, |this, cx| this.take(read, cx)) else {
                    return;
                };
                // A share of the executor (a count): its timers, between two updates.
                let executor = cx.background_executor().clone();
                let timer = |wait| executor.timer(wait);
                let Some(frames) = frames else {
                    timer(motion::pulse_steps(FIRST) + motion::until_pulse_step()).await;
                    continue;
                };
                for frame in 2..=frames {
                    timer(motion::until_pulse_multiple(STEPS / frames)).await;
                    let slid = this.update(cx, |this, cx| {
                        this.frame = frame;
                        cx.notify();
                    });
                    if slid.is_err() {
                        return;
                    }
                }
                timer(motion::until_pulse_multiple(STEPS)).await;
            }
        }));
    }

    /// A read of the machine: the figures and the curves take it, and it says in how many frames
    /// it slides in. None: only what the next is measured against.
    fn take(&mut self, read: Counters, cx: &mut Context<Self>) -> Option<u32> {
        if !self.meter.take(read, Instant::now()) {
            return None;
        }
        let percent = |of| self.meter.ago(of, 0).map(|s| s.percent());
        let (processor, memory) = (percent(Of::Processor), percent(Of::Memory));
        self.processor.follow(processor);
        self.memory.follow(memory);
        self.frame = 1;
        self.frames = match self.shown.front && !cx.theme().reduce_motion {
            true => self.hops.get(),
            false => 1,
        };
        cx.notify();
        Some(self.frames)
    }

    /// How many of the `step` pixels the latest sample takes are in.
    fn entered(&self, step: u32) -> u32 {
        step * self.frame / self.frames
    }

    fn open_card(&mut self, after: Duration, cx: &mut Context<Self>) {
        // Shared with the card's reads: the engine reads on its own runtime.
        let engine = Arc::clone(&self.model.read(cx).engine);
        self.card.open(engine, after, cx);
    }

    fn close_card(&mut self, cx: &mut Context<Self>) {
        if self.card.close() {
            cx.notify();
        }
    }

    /// One half: its name, its figure at its end, its curve under them.
    fn half(&self, of: Of, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (name, figure) = match of {
            Of::Processor => (s::meter_processor_short(), &self.processor),
            Of::Memory => (s::meter_memory_short(), &self.memory),
        };
        let pressed = self.meter.pressed(of);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_muted)
                    .child(name)
                    .child(
                        div()
                            .when(pressed, |d| {
                                d.text_color(theme.text).font_weight(FontWeight::MEDIUM)
                            })
                            // Shared: the words made with the sample.
                            .child(figure.words.clone()),
                    ),
            )
            .child(Curve {
                meter: cx.entity(),
                of,
            })
    }
}

impl Render for MachineMeter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Three colors, copied out of the theme: no copy of the theme itself.
        let (hover, active, pressed) = {
            let t = cx.theme();
            (t.bg_hover, t.bg_active, t.bg_pressed)
        };
        let ring = focus_visible(cx) && self.focus.is_focused(window);
        let halves = div()
            .id("machine-meter")
            .relative()
            .track_focus(&self.focus)
            .flex()
            .gap(space::S4)
            .px(space::S3)
            .py(space::S2)
            .rounded(radius::SM)
            .cursor_pointer()
            .when(self.shown.open, |d| d.bg(active))
            .hover(|d| d.bg(hover))
            .active(|d| d.bg(pressed))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                alpaa_ui::focus::note_pointer(window, cx);
                window.prevent_default();
            })
            // Its menu opens (`workspace::side_foot`): the card would lie over it.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| this.close_card(cx)),
            )
            .on_hover(cx.listener(|this, over: &bool, _, cx| match over {
                true => this.open_card(CARD_AFTER, cx),
                false => this.close_card(cx),
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_card(cx);
                // Allocated: the action, once a click.
                window.dispatch_action(Box::new(OpenMachine), cx);
            }))
            .child(self.half(Of::Processor, cx))
            .child(self.half(Of::Memory, cx))
            .when(ring, |d| {
                d.child(alpaa_ui::focus::focus_ring(radius::SM, cx))
            });
        div()
            .relative()
            // Set in as the list's rows are: its words start under theirs.
            .px(space::S2)
            .child(halves)
            .children(self.render_card(cx))
    }
}
