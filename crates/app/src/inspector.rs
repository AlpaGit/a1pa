//! The memory inspector: what the model sees of this conversation (docs/MEMORY.md §5), line by
//! line, oldest first. A summary opens into its two halves, down to the messages, as the model's
//! zoom does. Snapshots are taken off the UI thread; a view of a thousand lines or so is drawn as
//! a virtualized list. Over the lines, what the conversation took since it began (its tokens, the
//! share read from the cache, its cost where a call had a price: `tally::Used`) and where the
//! last turn's context went (`context`).

mod context;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use alpaa_core::Part;
use alpaa_memory::Snapshot;
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{
    ActiveTheme, Autoscroll, Icon, IconName, IconSize, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ListAlignment, ListState,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Task,
    Window, div, list, prelude::FluentBuilder, px,
};

use crate::model::{Change, Model};
use crate::strings as s;

/// How often what the conversation took is read again while the inspector follows it: a read
/// opens the tally's files, and its figures move once a call ends.
const USED_EVERY: Duration = Duration::from_secs(5);

/// A line as shown: a node of the view, or a half opened under it.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    part: Part,
    text: Option<String>,
    depth: usize,
}

pub struct Inspector {
    model: Entity<Model>,
    snap: Option<Snapshot>,
    /// The conversation the snapshot is of.
    of: Option<String>,
    /// Summaries opened into their halves, and the halves fetched.
    open: HashSet<Part>,
    halves: HashMap<Part, Vec<(Part, String)>>,
    rows: Vec<Shown>,
    list: ListState,
    /// The kind of call whose context the head shows (`context`).
    call: alpaa_engine::context::Call,
    /// What each conversation looked at used, as last read (a few numbers each): shown at once
    /// when it shows again, while the next read runs.
    used: HashMap<String, alpaa_engine::tally::Used>,
    /// The conversation last read, and when that read began.
    used_at: Option<(String, Instant)>,
    /// A read of it is on its way (`_used` holds it), and a change came meanwhile: one more
    /// read follows it.
    used_pending: bool,
    used_stale: bool,
    _used: Option<Task<()>>,
    /// When the page was last drawn: the tally is read only for a page that shows.
    drawn: Option<Instant>,
    _snapshot: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl Inspector {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let subs = vec![
            cx.subscribe(&model, |this: &mut Inspector, _, ch: &Change, cx| {
                if matches!(ch, Change::Memory(_) | Change::Thread(_) | Change::List) {
                    this.refresh(cx);
                }
                // Where a call's context went: the head alone is measured again, for the
                // conversation shown only; a call ended, what it used is read again.
                if let Change::Context(id) = ch
                    && this.of.as_deref() == Some(id.as_str())
                {
                    this.list.splice(0..1, 1);
                    if this.drawn_lately() {
                        // Shared: the engine's handle, for the read off the UI thread; the id
                        // copied past the model's borrow.
                        let engine = std::sync::Arc::clone(&this.model.read(cx).engine);
                        let id = id.clone();
                        this.read_used(&engine, Some(&id), false, cx);
                    }
                    cx.notify();
                }
            }),
        ];
        let mut this = Inspector {
            model,
            snap: None,
            of: None,
            open: HashSet::new(),
            halves: HashMap::new(),
            rows: Vec::new(),
            // The head first (its title, its figures, where the context goes), then the lines.
            list: ListState::new(1, ListAlignment::Top, px(600.)),
            call: alpaa_engine::context::Call::Turn,
            used: HashMap::new(),
            used_at: None,
            used_pending: false,
            used_stale: false,
            _used: None,
            drawn: None,
            _snapshot: None,
            _subs: subs,
        };
        this.refresh(cx);
        this
    }

    /// Takes a new snapshot, off the UI thread (it locks the memory a moment), and reads again
    /// what the conversation took when it is another one or its last read is old enough.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (engine, current) = {
            let m = self.model.read(cx);
            // Shared: the engine's handle, for the snapshot taken off the UI thread; the id
            // owned by that task.
            (std::sync::Arc::clone(&m.engine), m.current.clone())
        };
        if self.drawn_lately() {
            self.read_used(&engine, current.as_deref(), false, cx);
        }
        self._snapshot = Some(cx.spawn(async move |this, cx| {
            let id = current.clone();
            let snap = cx
                .background_spawn(async move { id.and_then(|id| engine.snapshot(&id)) })
                .await;
            this.update(cx, |this, cx| {
                if current != this.of {
                    this.of = current;
                    this.open.clear();
                    this.halves.clear();
                    this.rows.clear();
                    this.list.reset(1);
                }
                this.snap = snap;
                this.relayout(cx);
            })
            .ok();
        }));
    }

    /// The page shows (the workspace tells it): what the conversation used is read now.
    pub fn shown(&mut self, cx: &mut Context<Self>) {
        // Shared: the engine's handle, for the read off the UI thread; the id copied past the
        // model's borrow.
        let (engine, current) = {
            let m = self.model.read(cx);
            (std::sync::Arc::clone(&m.engine), m.current.clone())
        };
        self.drawn = Some(Instant::now());
        self.read_used(&engine, current.as_deref(), true, cx);
    }

    /// Whether the page was drawn a moment ago: a hidden page reads nothing.
    fn drawn_lately(&self) -> bool {
        self.drawn
            .is_some_and(|d| d.elapsed() < Duration::from_secs(2))
    }

    /// What conversation `id` used, read off the UI thread: now for another conversation (or
    /// `now`), else once its last read is `USED_EVERY` old; a change while a read runs makes one
    /// more read follow it, so the figures of a call that just ended always come. The head is
    /// measured again when they change.
    fn read_used(
        &mut self,
        engine: &std::sync::Arc<alpaa_engine::Engine>,
        id: Option<&str>,
        now: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = id else {
            return;
        };
        let wait = match &self.used_at {
            Some((of, _)) if of == id && self.used_pending => {
                self.used_stale = true;
                return;
            }
            Some((of, at)) if of == id && !now => USED_EVERY.saturating_sub(at.elapsed()),
            _ => Duration::ZERO,
        };
        // Owned: the read's conversation, kept to tell its answer; the engine's handle shared
        // with the task that reads.
        let (id, engine) = (id.to_string(), std::sync::Arc::clone(engine));
        // Copied: the conversation is kept here as the task reads it.
        self.used_at = Some((id.clone(), Instant::now() + wait));
        self.used_pending = true;
        self.used_stale = false;
        self._used = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let used = engine.used(&id).await;
            this.update(cx, |this, cx| {
                this.used_pending = false;
                if let Some(used) = used
                    && this.used.get(&id) != Some(&used)
                {
                    // Copied: the id keys the answer, and the next read may name it.
                    this.used.insert(id.clone(), used);
                    this.list.splice(0..1, 1);
                    cx.notify();
                }
                if std::mem::take(&mut this.used_stale) {
                    this.read_used(&engine, Some(&id), false, cx);
                }
            })
            .ok();
        }));
    }

    /// Rows from the snapshot and the opened summaries; rows that stayed keep their height.
    fn relayout(&mut self, cx: &mut Context<Self>) {
        let mut rows = Vec::new();
        if let Some(snap) = &self.snap {
            for line in &snap.view {
                self.push(&mut rows, line.part, line.text.clone(), 0);
            }
        }
        let same = self
            .rows
            .iter()
            .zip(&rows)
            .take_while(|(a, b)| a == b)
            .count();
        // The head is measured again (what it says may have changed); the lines after it that
        // stayed keep their height.
        self.list.splice(0..1, 1);
        self.list
            .splice(same + 1..self.rows.len() + 1, rows.len() - same);
        self.rows = rows;
        cx.notify();
    }

    fn push(&self, rows: &mut Vec<Shown>, part: Part, text: Option<String>, depth: usize) {
        rows.push(Shown { part, text, depth });
        if self.open.contains(&part)
            && let Some(halves) = self.halves.get(&part)
        {
            for (half, text) in halves {
                self.push(rows, *half, Some(text.clone()), depth + 1);
            }
        }
    }

    /// Opens a summary into its two halves (fetched off the UI thread), or closes it.
    fn toggle(&mut self, part: Part, cx: &mut Context<Self>) {
        if part.l == 0 {
            return;
        }
        if !self.open.insert(part) {
            self.open.remove(&part);
            self.relayout(cx);
            return;
        }
        if self.halves.contains_key(&part) {
            self.relayout(cx);
            return;
        }
        let (engine, current) = {
            let m = self.model.read(cx);
            (m.engine.clone(), m.current.clone())
        };
        let Some(id) = current else { return };
        cx.spawn(async move |this, cx| {
            let (l, i) = (part.l - 1, part.i * 2);
            let halves = cx
                .background_spawn(async move { engine.level(&id, l, i, 2) })
                .await
                .unwrap_or_default();
            this.update(cx, |this, cx| {
                this.halves.insert(part, halves);
                this.relayout(cx);
            })
            .ok();
        })
        .detach();
    }

    fn render_line(&self, ix: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        if ix == 0 {
            return self.render_head(cx);
        }
        let theme = cx.theme().clone();
        let Some(line) = self.rows.get(ix - 1).cloned() else {
            return div().into_any_element();
        };
        let opens = line.part.l > 0;
        let open = self.open.contains(&line.part);
        let part = line.part;
        div()
            .w_full()
            .flex()
            .justify_center()
            .px(space::S6)
            .pb(space::S1)
            .child(
                div()
                    .id(SharedString::from(format!("line-{}", line.part)))
                    .w_full()
                    .max_w(size::READING_WIDTH)
                    .flex()
                    // Halves sit under their summary, one step in per level opened.
                    .pl(space::S4 * line.depth as f32)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(space::S1)
                            .px(space::S3)
                            .py(space::S2)
                            .rounded(radius::SM)
                            .when(opens, |d| d.bg(theme.bg_surface))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(space::S1)
                                    .font_family(theme.font_mono.clone())
                                    .text_scale(TextSize::Xs)
                                    .text_color(theme.text_faint)
                                    .when(opens, |d| {
                                        d.child(
                                            Icon::new(if open {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .size(IconSize::Sm)
                                            .color(theme.text_faint),
                                        )
                                    })
                                    .child(line.part.to_string()),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .text_scale(TextSize::Sm)
                                    .text_color(if line.text.is_some() {
                                        theme.text_muted
                                    } else {
                                        theme.text_faint
                                    })
                                    .child(line.text.unwrap_or_else(|| s::not_summarized().into())),
                            ),
                    )
                    .when(opens, |d| {
                        d.cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle(part, cx)))
                    }),
            )
            .into_any_element()
    }
}

impl Inspector {
    /// The head, the list's first item: it scrolls away with the lines.
    fn render_head(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = cx.theme().clone();
        let stats = match &self.snap {
            Some(snap) => s::inspector_stats()
                .replace("{count}", &snap.count.to_string())
                .replace("{lines}", &snap.view.len().to_string())
                .replace("{size}", &s::bytes(snap.view_bytes))
                .replace("{building}", &snap.building.to_string()),
            None => s::inspector_none().to_string(),
        };
        // What the conversation shown took: its line, and where its tokens went under it.
        let used = self.of.as_ref().and_then(|id| self.used.get(id)).map(|t| {
            use alpaa_engine::tally::said;
            (said::used(t, s::dollars), said::used_parts(t))
        });
        div()
            .w_full()
            .flex()
            .justify_center()
            .px(space::S6)
            .pt(space::S8)
            .pb(space::S4)
            // The reading width's row, its column a flexible child, as each line's: a column that
            // takes the reading width itself was measured without it, its wrapped texts and rows
            // on another number of lines than they were drawn on.
            .child(
                div().w_full().max_w(size::READING_WIDTH).flex().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(space::S2)
                        .px(space::S3)
                        .child(
                            div()
                                .text_scale(TextSize::Xl)
                                .text_color(theme.text)
                                .child(s::memory()),
                        )
                        .child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_muted)
                                .child(stats),
                        )
                        .children(used.map(|(line, parts)| {
                            div()
                                .flex()
                                .flex_col()
                                .text_scale(TextSize::Sm)
                                .child(div().text_color(theme.text_muted).child(line))
                                .when(!parts.is_empty(), |d| {
                                    d.child(div().text_color(theme.text_faint).child(parts))
                                })
                        }))
                        .children(self.render_context(cx)),
                ),
            )
            .into_any_element()
    }
}

impl Render for Inspector {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawn = Some(Instant::now());
        div()
            .size_full()
            .flex()
            .flex_col()
            .autoscroll(&self.list)
            .scrollbar("inspector-bar", &self.list)
            .child(
                list(
                    self.list.clone(),
                    cx.processor(|this: &mut Inspector, ix: usize, _window, cx| {
                        this.render_line(ix, cx)
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
    }
}
