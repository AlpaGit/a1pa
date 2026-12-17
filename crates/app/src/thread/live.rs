//! The reply being written: drawn at most every `STREAM_FRAME`, its whole words only
//! (`stream::ready_len`), at its source's pace (`stream::Pace`), the wait's count-down drawn
//! again now and then, and the "at work" pulse moved on in steps.

use std::time::Duration;

use alpaa_ui::{ActiveTheme, motion};
use gpui::Context;

use crate::strings as s;

use super::{STREAM_FRAME, ThreadView};

impl ThreadView {
    /// The reply being written grew: it is drawn on the next frame, with what came meanwhile.
    pub(super) fn stream(&mut self, cx: &mut Context<Self>) {
        if self._stream_frame.is_some() {
            return;
        }
        self._stream_frame = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STREAM_FRAME).await;
            this.update(cx, |this, cx| {
                this._stream_frame = None;
                this.draw_stream(cx);
            })
            .ok();
        }));
    }

    /// Only the row of the reply is laid out again, and only if what it shows changed.
    pub(super) fn draw_stream(&mut self, cx: &mut Context<Self>) {
        if !self.shows_live {
            self.sync(false, cx);
            return;
        }
        // No splice: GPUI measures a visible row again at every frame, and one out of view is
        // measured once it comes back. A splice would forget its height until the next frame,
        // and a wheel turned meanwhile would be counted from a list without it: the view would
        // jump.
        if self.follow_live(cx) {
            cx.notify();
        }
    }

    /// The live reply's text, up to what is whole (`stream::ready_len`), at its source's pace
    /// (`stream::Pace`: a burst is revealed over the gap between bursts, a frame at a time). Only
    /// the new piece is copied: a long reply never costs a copy of itself per frame. Says if
    /// anything changed.
    pub(super) fn follow_live(&mut self, cx: &mut Context<Self>) -> bool {
        let now = std::time::Instant::now();
        let (generation, ready, change, thought_ready, thought) = {
            let Some(t) = self.model.read(cx).thread_of(self.id.as_deref()) else {
                return false;
            };
            let text = &t.streaming;
            if t.stream_gen != self.live_gen {
                self.pace.restart();
            }
            let ready = self.pace.show(text, now);
            let change = if t.stream_gen != self.live_gen || ready < self.live_len {
                Some((true, text[..ready].to_string()))
            } else if ready > self.live_len {
                match text.get(self.live_len..ready) {
                    Some(piece) => Some((false, piece.to_string())),
                    None => Some((true, text[..ready].to_string())),
                }
            } else {
                None
            };
            // The thought likewise, whole, up to what is whole: only the new piece is copied.
            let thinking = &t.thinking;
            let thought_ready = alpaa_engine::stream::ready_len(thinking);
            let thought = if t.stream_gen != self.live_gen || thought_ready < self.thinking_len {
                Some((true, thinking[..thought_ready].to_string()))
            } else if thought_ready > self.thinking_len {
                match thinking.get(self.thinking_len..thought_ready) {
                    Some(piece) => Some((false, piece.to_string())),
                    None => Some((true, thinking[..thought_ready].to_string())),
                }
            } else {
                None
            };
            (t.stream_gen, ready, change, thought_ready, thought)
        };
        let changed = change.is_some() || thought.is_some();
        match change {
            Some((true, text)) => self.live.update(cx, |m, cx| m.set_source(text, cx)),
            Some((false, piece)) => self.live.update(cx, |m, cx| m.push_str(&piece, cx)),
            None => {}
        }
        match thought {
            Some((true, text)) => self.thought.update(cx, |m, cx| m.set_source(text, cx)),
            Some((false, piece)) => self.thought.update(cx, |m, cx| m.push_str(&piece, cx)),
            None => {}
        }
        self.live_len = ready;
        self.live_gen = generation;
        self.thinking_len = thought_ready;
        // What arrived is still being revealed: the next frame comes though nothing new does
        // (only while the reply is drawn: a window far from the end leaves it for later).
        if self.shows_live && self.pace.next_frame(now).is_some() {
            self.stream(cx);
        }
        changed
    }

    /// While a turn waits until a known time, "in 12 min" is drawn again when its text changes,
    /// and only then: nothing else redraws the thread meanwhile, and nothing ticks.
    pub(super) fn count_down(&mut self, until: Option<i64>, cx: &mut Context<Self>) {
        if until == self.count_down_to && (until.is_none() || self._count_down.is_some()) {
            return;
        }
        self.count_down_to = until;
        let Some(at) = until else {
            self._count_down = None;
            return;
        };
        self._count_down = Some(cx.spawn(async move |this, cx| {
            loop {
                let now = chrono::Utc::now().timestamp_millis();
                let Some(wait) = s::duration_changes_in(at - now) else {
                    return;
                };
                // Just past the change: the label reads its new text when drawn.
                let wait = Duration::from_millis(wait as u64 + 5);
                cx.background_executor().timer(wait).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }));
    }

    /// While a turn is at work, the pulse moves on a step at a time: a frame a few times a beat,
    /// never at every vsync, and none while no window is shown (minimized, hidden).
    pub(super) fn pulse(&mut self, at_work: bool, cx: &mut Context<Self>) {
        // The turn's timer counts from when the engine began it: the same in every interface,
        // whenever this one joined or came back to it (`waiting::at_work`).
        self.turn_began = at_work
            .then(|| {
                let t = self.model.read(cx).thread_of(self.id.as_deref())?;
                alpaa_engine::waiting::at_work(t.began, &t.roots).map(|(_, at)| at)
            })
            .flatten();
        if !at_work {
            self._pulse = None;
            return;
        }
        if self._pulse.is_some() {
            return;
        }
        self._pulse = Some(cx.spawn(async move |this, cx| {
            loop {
                // Still, under reduced motion (read at each step: it may change mid-turn): only
                // the timer moves, when its text changes.
                let (still, began) = this
                    .update(cx, |this, cx| (cx.theme().reduce_motion, this.turn_began))
                    .unwrap_or((false, None));
                let wait = match (still, began) {
                    (true, Some(at)) => Duration::from_millis(
                        alpaa_engine::waiting::changes_in(
                            chrono::Utc::now().timestamp_millis() - at,
                        ) as u64
                            + 5,
                    ),
                    // On the app's one pulse clock: the list's mark moves in the same frame.
                    _ => motion::until_pulse_step(),
                };
                cx.background_executor().timer(wait).await;
                let shown = cx.update(crate::screen::any_shown).unwrap_or(false);
                if !shown {
                    continue;
                }
                let moved = this.update(cx, |this, cx| {
                    // The line shows only until the reply's first words: nothing to move after.
                    if this.live_len > 0 {
                        return;
                    }
                    this.pulse = motion::pulse_step();
                    cx.notify();
                });
                if moved.is_err() {
                    return;
                }
            }
        }));
    }
}
