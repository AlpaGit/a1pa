//! The project's latest screenshots, virtualized and refreshed only while the gallery is open.

mod thumb;
mod view;

use crate::model::Model;
use alpaa_engine::progress::{Gallery, Shot};
use gpui::{
    AppContext, Context, Entity, EventEmitter, FocusHandle, ListAlignment, ListState, Subscription,
    Task, Window,
};
use std::{collections::VecDeque, path::PathBuf, sync::Arc, time::Duration};
use thumb::Thumb;

pub const TOGGLE_KEYS: &str = "secondary-alt-p";
pub enum ProgressEvent {
    Close,
}

pub struct ProgressPanel {
    model: Entity<Model>,
    pub open: bool,
    owner: Option<String>,
    shots: Vec<Shot>,
    pending: Option<Gallery>,
    partial: bool,
    unreadable: bool,
    loading: bool,
    selected: usize,
    list: ListState,
    zoom_list: ListState,
    focus: FocusHandle,
    zoom_focus: FocusHandle,
    zoom: Option<Entity<Thumb>>,
    thumbs: VecDeque<(PathBuf, u64, Entity<Thumb>)>,
    _look: Option<Task<()>>,
    _tick: Option<Task<()>>,
    _model: Subscription,
}

impl EventEmitter<ProgressEvent> for ProgressPanel {}

impl ProgressPanel {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&model, |this: &mut Self, _, cx| {
            if this.open && this.owner.as_ref() != this.model.read(cx).current.as_ref() {
                this.look(true, cx);
            }
        });
        Self {
            model,
            open: false,
            owner: None,
            shots: Vec::new(),
            pending: None,
            partial: false,
            unreadable: false,
            loading: false,
            selected: 0,
            list: ListState::new(0, ListAlignment::Top, alpaa_ui::size::PICTURE),
            zoom_list: ListState::new(0, ListAlignment::Top, alpaa_ui::size::PICTURE),
            focus: cx.focus_handle().tab_stop(true),
            zoom_focus: cx.focus_handle(),
            zoom: None,
            thumbs: VecDeque::new(),
            _look: None,
            _tick: None,
            _model: subscription,
        }
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.look(true, cx);
            self._tick = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs(10))
                        .await;
                    if this
                        .update(cx, |this, cx| {
                            if !this.loading {
                                this.look(false, cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        } else {
            self._tick = None;
            self._look = None;
            self.zoom = None;
            self.selected = self.selected.min(2);
            self.thumbs.clear();
            self.loading = false;
        }
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window) {
        window.focus(&self.focus);
    }

    pub fn focus_handle(&self) -> FocusHandle {
        // A counted focus handle lets the workspace's F6 navigation reach the gallery grid.
        self.focus.clone()
    }

    fn look(&mut self, replace: bool, cx: &mut Context<Self>) {
        // Owned owner id follows the active conversation, including a switch during a scan.
        let owner = self.model.read(cx).current.clone();
        let switched = self.owner != owner;
        if switched {
            self.partial = false;
            self.unreadable = false;
            self.shots.clear();
            self.pending = None;
            self.thumbs.clear();
            self.zoom = None;
            self.list.reset(0);
            self.zoom_list.reset(0);
            self.selected = 0;
        }
        self.owner = owner;
        let Some(id) = self.owner.clone() else {
            self.loading = false;
            cx.notify();
            return;
        };
        self.loading = true;
        // Runtime handle and id outlive the callback; the scanner owns paths, never image bytes.
        let engine = Arc::clone(&self.model.read(cx).engine);
        self._look = Some(cx.spawn(async move |this, cx| {
            let gallery = engine.progress_gallery(&id).await;
            let _ = this.update(cx, |this, cx| {
                if !this.open || this.owner.as_ref() != Some(&id) {
                    return;
                }
                this.loading = false;
                if replace || switched {
                    this.apply(gallery, cx);
                } else if this.shots != gallery.shots {
                    this.pending = Some(gallery);
                    cx.notify();
                } else {
                    this.pending = None;
                    this.partial = gallery.partial;
                    this.unreadable = gallery.unreadable;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn apply(&mut self, gallery: Gallery, cx: &mut Context<Self>) {
        self.shots = gallery.shots;
        self.partial = gallery.partial;
        self.unreadable = gallery.unreadable;
        self.pending = None;
        self.selected = self.selected.min(self.shots.len().min(3).saturating_sub(1));
        self.thumbs.clear();
        self.list.reset(self.shots.len().min(3));
        self.zoom_list.reset(self.shots.len());
        cx.notify();
    }

    fn thumbnail(&mut self, index: usize, cx: &mut Context<Self>) -> Entity<Thumb> {
        let shot = &self.shots[index];
        if let Some(at) = self
            .thumbs
            .iter()
            .position(|(p, d, _)| p == &shot.path && *d == shot.modified)
        {
            // Move the cache entry; only a GPUI entity handle is shared with the row.
            let entry = self
                .thumbs
                .remove(at)
                .unwrap_or_else(|| unreachable!("cache index was found"));
            let entity = entry.2.clone();
            self.thumbs.push_back(entry);
            return entity;
        }
        // Paths survive asynchronous decoding; cached pixels are limited to 24 small previews.
        let path = shot.path.clone();
        let thumb = cx.new(|cx| Thumb::new(path.clone(), 640, cx));
        self.thumbs.push_back((path, shot.modified, thumb.clone()));
        while self.thumbs.len() > 24 {
            self.thumbs.pop_front();
        }
        thumb
    }

    fn choose(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.shots.is_empty() {
            return;
        }
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.shots.len().min(3) - 1);
        self.list.scroll_to_reveal_item(self.selected);
        cx.notify();
    }

    fn enlarge(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shot) = self.shots.get(at) else {
            return;
        };
        self.selected = at;
        self.zoom_list.scroll_to_reveal_item(at);
        // The enlarged view owns its path until decoding ends; no screenshot is copied on disk.
        let path = shot.path.clone();
        self.zoom = Some(cx.new(|cx| Thumb::new(path, 2560, cx)));
        window.focus(&self.zoom_focus);
        cx.notify();
    }

    fn close_zoom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom = None;
        self.selected = self.selected.min(2);
        self.list.scroll_to_reveal_item(self.selected);
        window.focus(&self.focus);
        cx.notify();
    }
}
