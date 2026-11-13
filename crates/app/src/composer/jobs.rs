//! Over the composer, the work the conversation's coding agent runs in the background
//! (`alpaa_engine::jobs`): one quiet line each, three at most (more: one line counts them and
//! opens the list above it, with "Stop all"), what it does and for how long, "Output" to open the
//! end of what it writes just above its line (read again each second while it shows), and
//! "Stop". Nothing while none runs. The block grows upward from the composer, and what opens goes
//! above the line that opened it: the button just pressed never moves from under the pointer.

use std::time::Duration;

use alpaa_core::{Job, JobKind};
use alpaa_engine::jobs::{self, said};
use alpaa_ui::{
    ActiveTheme, Icon, IconButton, IconName, IconSize, OneLine, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Task, div, px};

use super::Composer;

/// Lines shown one by one; more are counted in one line until it opens.
const SHOWN: usize = 3;
/// How often an output that shows is read again.
const READ_EVERY: Duration = Duration::from_secs(1);
/// The lines of an output shown: its end, each cut at the box's width.
const TAIL_LINES: usize = 8;

/// The lines' own state: the job whose output shows, and what was read of it.
#[derive(Default)]
pub(super) struct JobsView {
    /// The conversation and the job whose output shows.
    open: Option<(String, String)>,
    /// Its output's end as last read: None, not read yet; Some(None), it can't be read.
    output: Option<Option<String>>,
    /// Reads it again while it shows; dropped, it stops.
    _reading: Option<Task<()>>,
    /// More than `SHOWN` run, and their list is open.
    all: bool,
    /// Draws the lines again when how long one has run says something else (`jobs::next_change`),
    /// for the starts it was made for.
    _tick: Option<Task<()>>,
    tick_for: Vec<i64>,
}

fn icon(kind: JobKind) -> IconName {
    match kind {
        JobKind::Command => IconName::Terminal,
        JobKind::Monitor => IconName::Eye,
        JobKind::Agent => IconName::MessageSquare,
        JobKind::Other => IconName::Clock,
    }
}

impl Composer {
    pub(super) fn render_jobs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.model.read(cx);
        let id = self.draft_of.as_deref()?;
        // Cloned: drawn past the model's borrow (each line takes the context), a few short
        // strings a job. A subagent of the CLI's shows in the track, with its thread.
        let list: Vec<alpaa_core::Job> = (model.threads.get(id)?.jobs.iter())
            .filter(|j| j.agent.is_none())
            .cloned()
            .collect();
        if list.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let now = chrono::Utc::now().timestamp_millis();
        let mut col = div()
            .w_full()
            .max_w(size::READING_WIDTH)
            .flex()
            .flex_col()
            // On the folder chip's and the track's edge, as the wake-ups' lines.
            .px(space::S1);
        let counted = list.len() > SHOWN;
        let opened = counted && self.jobs.all;
        for job in &list {
            let open = self
                .jobs
                .open
                .as_ref()
                .is_some_and(|(c, j)| c == id && *j == job.id);
            // Counted and folded, the job whose output shows stays, above the line that counts.
            if counted && !opened && !open {
                continue;
            }
            if open {
                col = col.child(self.job_output_box(counted, cx));
            }
            col = col.child(self.job_line(id, job, now, counted, cx));
        }
        if counted {
            // Owned: the click names the conversation past the model's borrow.
            let stop_conv = id.to_string();
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .min_h(size::CONTROL_SM)
                    .pl(space::S2)
                    .child(
                        Icon::new(IconName::Terminal)
                            .size(IconSize::Sm)
                            .color(theme.text_faint),
                    )
                    .child(
                        // Flex: a line in a block is laid out at no width (`OneLine`).
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(OneLine::new(jobs::line(&list))),
                    )
                    .child(
                        // The list opens above: up to open it, down to fold it.
                        IconButton::new(
                            "jobs-all",
                            if opened {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronUp
                            },
                            if opened {
                                said::list_close()
                            } else {
                                said::list_open()
                            },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.jobs.all = !this.jobs.all;
                            cx.notify();
                        })),
                    )
                    .child(
                        IconButton::new("jobs-stop-all", IconName::X, said::stop_all()).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.model.read(cx).engine.stop_jobs(&stop_conv, None);
                            }),
                        ),
                    ),
            );
        }
        Some(col.into_any_element())
    }

    fn job_line(
        &self,
        id: &str,
        job: &Job,
        now: i64,
        indented: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Cloned: the theme's colors and fonts, read past the context's borrow (an Arc inside).
        let theme = cx.theme().clone();
        let open = self
            .jobs
            .open
            .as_ref()
            .is_some_and(|(c, j)| c == id && *j == job.id);
        // Owned: the clicks name the job past the model's borrow.
        let (conv, jid) = (id.to_string(), job.id.clone());
        let (stop_conv, stop_job) = (id.to_string(), job.id.clone());
        // Allocated: the buttons' ids, once per line drawn.
        let out_id = SharedString::from(format!("job-out-{}", job.id));
        let stop_id = SharedString::from(format!("job-stop-{}", job.id));
        // Allocated: the line's words, once per line drawn (a few dozen bytes).
        let what = match job.what.trim() {
            "" => jobs::kind(job.kind).to_string(),
            w => alpaa_engine::words::plain(w),
        };
        div()
            .flex()
            .items_center()
            .gap(space::S2)
            .min_h(size::CONTROL_SM)
            .pl(if indented { space::S6 } else { space::S2 })
            .child(
                Icon::new(icon(job.kind))
                    .size(IconSize::Sm)
                    .color(theme.text_faint),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .child(OneLine::new(what)),
            )
            .child(
                div()
                    .flex_none()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(jobs::ran(job.since, now)),
            )
            .child(
                IconButton::new(
                    out_id,
                    IconName::FileText,
                    if open {
                        said::output_close()
                    } else {
                        said::output()
                    },
                )
                .selected(open)
                .on_click(cx.listener(move |this, _, _, cx| {
                    // Copied: the click may come more than once.
                    this.toggle_job_output(conv.clone(), jid.clone(), cx);
                })),
            )
            .child(
                // Quiet, never read as the composer's own Stop.
                IconButton::new(stop_id, IconName::X, said::stop()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.model
                            .read(cx)
                            .engine
                            .stop_jobs(&stop_conv, Some(&stop_job));
                    },
                )),
            )
            .into_any_element()
    }

    /// The end of the open job's output, in the code's face, just above its line (indented as the
    /// line when the line is in the opened list): `TAIL_LINES` lines at most, each cut at the
    /// box's width, so the box never grows past them.
    fn job_output_box(&self, indented: bool, cx: &mut Context<Self>) -> AnyElement {
        // Cloned: the theme's colors and fonts, read past the context's borrow (an Arc inside).
        let theme = cx.theme().clone();
        let words = match &self.jobs.output {
            None => Some(said::reading()),
            Some(None) => Some(said::output_gone()),
            Some(Some(out)) if out.trim().is_empty() => Some(said::no_output()),
            Some(Some(_)) => None,
        };
        let shown = div()
            .ml(if indented { space::S8 } else { space::S6 })
            .mr(space::S2)
            .mt(space::S1)
            .px(space::S3)
            .py(space::S2)
            .rounded(radius::SM)
            .bg(theme.code_bg)
            .flex()
            .flex_col()
            .text_scale(TextSize::Xs);
        match (words, &self.jobs.output) {
            (Some(words), _) => shown
                // Cloned: the font's name, a shared string.
                .font_family(theme.font_ui.clone())
                .text_color(theme.text_faint)
                .child(words),
            (None, Some(Some(out))) => shown
                .font_family(theme.font_mono.clone())
                .text_color(theme.text_muted)
                // Allocated: a line each, cut at the box's width (`OneLine`), a few per frame.
                .children(jobs::tail(out, TAIL_LINES).split('\n').map(|l| {
                    div()
                        .flex()
                        .min_w_0()
                        .min_h(px(14.))
                        .child(OneLine::new(SharedString::from(l.to_string())))
                })),
            (None, _) => shown,
        }
        .into_any_element()
    }

    /// Shows job `job`'s output above its line (the palette), opening the list it is in.
    pub(super) fn show_job_output(&mut self, conv: &str, job: &str, cx: &mut Context<Self>) {
        let open = self
            .jobs
            .open
            .as_ref()
            .is_some_and(|(c, j)| c == conv && j == job);
        if !open && self.draft_of.as_deref() == Some(conv) {
            // Owned: the output shown names its conversation and its job.
            self.toggle_job_output(conv.to_string(), job.to_string(), cx);
        }
    }

    /// Opens job `job`'s output above its line, read now and each second while it shows; or
    /// closes it.
    fn toggle_job_output(&mut self, conv: String, job: String, cx: &mut Context<Self>) {
        if self
            .jobs
            .open
            .as_ref()
            .is_some_and(|(c, j)| *c == conv && *j == job)
        {
            self.jobs.open = None;
            self.jobs.output = None;
            self.jobs._reading = None;
            cx.notify();
            return;
        }
        // Shared: the engine's handle, for the reads off this borrow. Copied: the pair names the
        // output shown, and the reads name it too.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        self.jobs.open = Some((conv.clone(), job.clone()));
        self.jobs.output = None;
        self.jobs._reading = Some(cx.spawn(async move |this, cx| {
            loop {
                let out = engine.job_output(&conv, &job).await;
                let shown = this
                    .update(cx, |this, cx| {
                        this.jobs.output = Some(out);
                        cx.notify();
                    })
                    .is_ok();
                if !shown {
                    return;
                }
                cx.background_executor().timer(READ_EVERY).await;
            }
        }));
        cx.notify();
    }
}

impl Composer {
    /// Another conversation shows: the output open on the one before closes (its reads stop),
    /// and the lines of this one's work are drawn again when their times change.
    pub(super) fn jobs_shown(&mut self, cx: &mut Context<Self>) {
        let same = self
            .jobs
            .open
            .as_ref()
            .is_some_and(|(c, _)| self.draft_of.as_deref() == Some(c.as_str()));
        if !same {
            self.jobs.open = None;
            self.jobs.output = None;
            self.jobs._reading = None;
            self.jobs.all = false;
        }
        self.jobs._tick = None;
        // Copied: the id names the conversation past the composer's borrow.
        if let Some(id) = self.draft_of.clone() {
            self.jobs_changed(&id, cx);
        }
    }

    /// Conversation `id`'s background work changed: an output whose job ended closes, and the
    /// lines are drawn again when how long one has run says something else, while work runs in
    /// the conversation shown.
    pub(super) fn jobs_changed(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.draft_of.as_deref() != Some(id) {
            return;
        }
        let model = self.model.read(cx);
        let list = model
            .threads
            .get(id)
            .map(|t| t.jobs.as_slice())
            .unwrap_or_default();
        let still = self
            .jobs
            .open
            .as_ref()
            .is_none_or(|(c, j)| c != id || list.iter().any(|x| x.id == *j));
        // A subagent's work shows in the track, with no time of its own here.
        let running = list.iter().any(|j| j.agent.is_none());
        if !still {
            self.jobs.open = None;
            self.jobs.output = None;
            self.jobs._reading = None;
        }
        if !running {
            self.jobs._tick = None;
            self.jobs.all = false;
            return;
        }
        // Copied: the times of the work shown, a few numbers, kept to tell when they change.
        let since: Vec<i64> = list
            .iter()
            .filter(|j| j.agent.is_none())
            .map(|j| j.since)
            .collect();
        if self.jobs._tick.is_none() || self.jobs.tick_for != since {
            // Copied: one for the timer, one to compare with the next set.
            self.jobs.tick_for = since.clone();
            self.jobs._tick = Some(cx.spawn(async move |this, cx| {
                loop {
                    let now = chrono::Utc::now().timestamp_millis();
                    let next = since
                        .iter()
                        .map(|s| jobs::next_change(*s, now))
                        .min()
                        .unwrap_or(now + 60_000);
                    let wait = Duration::from_millis((next - now).max(0) as u64);
                    cx.background_executor().timer(wait).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }));
        }
    }
}
