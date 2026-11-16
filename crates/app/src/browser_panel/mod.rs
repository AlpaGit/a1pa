//! A native view of the engine's shared Chromium tabs. Only the latest CDP frame is retained.

mod annotations;
mod page;
mod preview;
mod sync;
mod view;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use alpaa_engine::browser::interface::{Command, TabView};
use alpaa_ui::{TextArea, TextAreaEvent, TextSize};
use gpui::{
    AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Image, ImageFormat,
    Pixels, Subscription, Task, Window,
};

use crate::model::Model;
use crate::strings as s;

pub const TOGGLE_KEYS: &str = "secondary-alt-j";

pub enum BrowserEvent {
    Close,
    Open,
    Preview,
}

pub struct BrowserPanel {
    model: Entity<Model>,
    pub open: bool,
    pub preview: bool,
    seen: u32,
    owner: Option<String>,
    viewer: String,
    tabs: Vec<TabView>,
    proposals: Vec<alpaa_engine::browser::previews::Preview>,
    selected: Option<u32>,
    shown: Option<u32>,
    renewed: std::time::Instant,
    address: Entity<TextArea>,
    address_dirty: bool,
    viewport: Option<(u32, u32)>,
    page_focus: FocusHandle,
    picture: Option<(u32, u64, Arc<Image>)>,
    annotation: Option<annotations::Selection>,
    retired: Vec<Arc<Image>>,
    active: bool,
    /// Shared on this UI thread with the canvas's layout callback, never across threads.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    busy: usize,
    installation: Option<gpui::SharedString>,
    error: Option<String>,
    _tick: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<BrowserEvent> for BrowserPanel {}

impl BrowserPanel {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::browser_address)
                .min_lines(1)
                .max_lines(1)
                .text_size(TextSize::Sm)
        });
        let mut subscriptions =
            vec![
                cx.subscribe(&address, |this: &mut Self, _, event, cx| match event {
                    TextAreaEvent::Submit => this.navigate(cx),
                    TextAreaEvent::Changed => this.address_dirty = true,
                    _ => {}
                }),
            ];
        subscriptions.push(cx.observe_window_activation(window, |p, window, cx| {
            p.active = window.is_window_active() || crate::screen::capture();
            p.refresh(cx);
        }));
        subscriptions.push(cx.on_release(|panel: &mut Self, cx| {
            if let (Some(owner), Some(page)) = (&panel.owner, panel.shown.take()) {
                // The engine enqueues this work immediately; dropping its receiver cannot
                // cancel the final unsubscribe when the window and its executor disappear.
                drop(panel.model.read(cx).engine.browser_command(
                    owner,
                    Command::Show {
                        page,
                        viewer: panel.viewer.clone(),
                        visible: false,
                    },
                ));
            }
        }));
        Self {
            model,
            open: false,
            preview: false,
            seen: 0,
            owner: None,
            // Owned once for this panel; repeated Show commands stay idempotent.
            viewer: format!("native-{:?}", cx.entity_id()),
            tabs: Vec::new(),
            proposals: Vec::new(),
            selected: None,
            shown: None,
            renewed: std::time::Instant::now(),
            address,
            address_dirty: false,
            viewport: None,
            page_focus: cx.focus_handle().tab_stop(true),
            picture: None,
            annotation: None,
            retired: Vec::new(),
            active: window.is_window_active() || crate::screen::capture(),
            // Shared only with layout callbacks on this thread; a borrow cannot outlive render.
            bounds: Rc::new(Cell::new(Bounds::default())),
            busy: 0,
            installation: None,
            error: None,
            _tick: Some(cx.spawn(async move |this, cx| {
                loop {
                    let Ok(visible) = this.update(cx, |p, cx| {
                        p.refresh(cx);
                        p.active && (p.open || p.preview)
                    }) else {
                        break;
                    };
                    cx.background_executor()
                        .timer(Duration::from_millis(if visible { 50 } else { 500 }))
                        .await;
                }
            })),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        self.preview = false;
        self.seen = self.tabs.last().map_or(self.seen, |t| t.number);
        if open {
            self.refresh(cx);
        } else if let Some(page) = self.shown.take() {
            self.send(
                Command::Show {
                    page,
                    // Owned by the runtime command; the panel retains its viewer identifier.
                    viewer: self.viewer.clone(),
                    visible: false,
                },
                cx,
            );
        }
        cx.notify();
    }

    pub fn focus_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.address.focus_handle(cx));
    }

    pub fn open_address(&mut self, url: String, cx: &mut Context<Self>) {
        if self.owner.is_none() {
            self.owner = Some(self.model.update(cx, |m, cx| m.new_conversation(cx)));
        }
        self.send(Command::Open { url }, cx);
    }

    pub fn dismiss_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = false;
        self.seen = self.tabs.last().map_or(self.seen, |t| t.number);
        if let Some(page) = self.shown.take() {
            // Owned identifier for an idempotent hide on the engine's runtime.
            self.send(
                Command::Show {
                    page,
                    viewer: self.viewer.clone(),
                    visible: false,
                },
                cx,
            );
        }
        cx.emit(BrowserEvent::Preview);
        cx.notify();
    }

    fn tab(&self) -> Option<&TabView> {
        self.tabs.iter().find(|t| Some(t.number) == self.selected)
    }

    fn retire_picture(&mut self) {
        if let Some((_, _, image)) = self.picture.take() {
            self.retired.push(image);
        }
    }

    fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.as_deref() else {
            return;
        };
        let opening = matches!(command, Command::Open { .. });
        let annotating = matches!(command, Command::Annotate { .. });
        let work = self.model.read(cx).engine.browser_command(owner, command);
        self.busy += 1;
        self.error = None;
        cx.notify();
        // Detached on purpose: hiding the panel does not cancel an interaction already sent.
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |p, cx| {
                p.busy = p.busy.saturating_sub(1);
                // Owned error words cross from the engine to the window once per failure.
                if let Err(why) = result {
                    p.error = Some(why.to_string());
                } else if annotating {
                    p.annotation = None;
                }
                if opening {
                    p.selected = None;
                }
                p.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn navigate(&mut self, cx: &mut Context<Self>) {
        let raw = self.address.read(cx).text();
        let raw = raw.trim();
        if raw.is_empty() {
            return;
        }
        // Owned text crosses the callback; the engine resolves it with the shared preferences.
        let url = raw.to_owned();
        self.address_dirty = false;
        if self.owner.is_none() {
            let owner = self.model.update(cx, |m, cx| m.new_conversation(cx));
            self.owner = Some(owner);
        }
        match self.selected {
            Some(page) => self.send(Command::Navigate { page, url }, cx),
            None => self.send(Command::Open { url }, cx),
        }
    }

    fn act(&mut self, action: &str, cx: &mut Context<Self>) {
        if let Some(page) = self.selected {
            // Owned: the runtime command outlives the button callback.
            self.send(
                Command::Act {
                    page,
                    action: action.to_owned(),
                },
                cx,
            );
        }
    }

    fn page_point(&self, position: gpui::Point<Pixels>) -> Option<(u32, f64, f64)> {
        let tab = self.tab()?;
        let bounds = self.bounds.get();
        let width = f64::from(f32::from(bounds.size.width));
        let height = f64::from(f32::from(bounds.size.height));
        let (w, h) = (tab.picture.width, tab.picture.height);
        if w <= 0. || h <= 0. {
            return None;
        }
        let scale = (width / w).min(height / h);
        let x =
            (f64::from(f32::from(position.x - bounds.origin.x)) - (width - w * scale) / 2.) / scale;
        let y = (f64::from(f32::from(position.y - bounds.origin.y)) - (height - h * scale) / 2.)
            / scale;
        (x >= 0. && x < w && y >= 0. && y < h).then_some((tab.number, x, y))
    }
}
