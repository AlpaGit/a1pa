//! The conversation's private app desktop. Only a visible, active panel asks for pixels.

mod view;

use crate::model::Model;
use alpaa_engine::bench::{Command, Snapshot, Window as AppWindow};
use alpaa_ui::{TextArea, TextAreaEvent, TextSize};
use gpui::{
    AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Image, ImageFormat,
    Pixels, Subscription, Task, Window,
};
use std::{
    cell::Cell,
    collections::VecDeque,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

pub const TOGGLE_KEYS: &str = "secondary-alt-b";
const CAPTURE_INTERVAL: Duration = Duration::from_millis(250);
pub enum BenchEvent {
    Close,
    Waiting,
}

pub struct BenchPanel {
    model: Entity<Model>,
    pub open: bool,
    pub waiting: bool,
    owner: Option<String>,
    windows: Vec<AppWindow>,
    selected: Option<u64>,
    available: bool,
    active: bool,
    busy: bool,
    next_capture: Instant,
    queue: VecDeque<(Command, Option<String>)>,
    text_pending: bool,
    error: Option<String>,
    error_action: bool,
    picture: Option<(u64, u32, u32, Arc<Image>)>,
    decoded: Option<Arc<gpui::RenderImage>>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    focus: FocusHandle,
    text: Entity<TextArea>,
    key: Entity<TextArea>,
    _tick: Task<()>,
    _subscriptions: Vec<Subscription>,
}
impl EventEmitter<BenchEvent> for BenchPanel {}

impl BenchPanel {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(alpaa_engine::bench::said::text)
                .min_lines(1)
                .max_lines(1)
                .text_size(TextSize::Sm)
        });
        let key = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(alpaa_engine::bench::said::key)
                .min_lines(1)
                .max_lines(1)
                .text_size(TextSize::Sm)
        });
        // Subscriptions own their callbacks for this panel's lifetime.
        let subscriptions = vec![
            cx.observe(&model, |p, _, cx| {
                // A selection clears the previous app immediately; streaming never triggers captures.
                if p.owner != p.model.read(cx).current {
                    p.poll(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&key, |p: &mut Self, _, event, cx| {
                if matches!(event, TextAreaEvent::Submit) {
                    p.send_key(cx)
                }
            }),
            cx.subscribe(&text, |p: &mut Self, _, event, cx| {
                if matches!(event, TextAreaEvent::Submit) {
                    p.insert(cx)
                }
            }),
            cx.observe_window_activation(window, |p, window, cx| {
                p.active = window.is_window_active() || crate::screen::capture();
                if !p.active {
                    p.retire(cx);
                }
                p.poll(cx);
            }),
        ];
        Self {
            model,
            open: false,
            waiting: false,
            owner: None,
            windows: Vec::new(),
            selected: None,
            available: alpaa_engine::bench::available(),
            active: window.is_window_active() || crate::screen::capture(),
            busy: false,
            next_capture: Instant::now(),
            queue: VecDeque::new(),
            text_pending: false,
            error: None,
            error_action: false,
            picture: None,
            decoded: None,
            // Layout callback and hit testing share bounds only on this UI thread.
            bounds: Rc::new(Cell::new(Bounds::default())),
            focus: cx.focus_handle().tab_stop(true),
            text,
            key,
            _subscriptions: subscriptions,
            _tick: cx.spawn(async move |this, cx| {
                loop {
                    let Ok(visible) = this.update(cx, |p, cx| {
                        p.poll(cx);
                        p.open && p.active
                    }) else {
                        break;
                    };
                    cx.background_executor()
                        .timer(if visible {
                            CAPTURE_INTERVAL
                        } else {
                            Duration::from_secs(2)
                        })
                        .await;
                }
            }),
        }
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        if !open {
            self.retire(cx);
        }
        self.poll(cx);
        cx.notify();
    }
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.text.focus_handle(cx));
    }
    fn retire(&mut self, cx: &mut Context<Self>) {
        if let Some((_, _, _, image)) = self.picture.take() {
            let decoded = self.decoded.take();
            let panel = cx.weak_entity();
            // Release even when hidden: a closed panel no longer gets render callbacks.
            cx.defer(move |cx| {
                if panel
                    .read_with(cx, |p, _| {
                        p.picture.as_ref().map(|(_, _, _, current)| current.id())
                    })
                    .ok()
                    .flatten()
                    == Some(image.id())
                {
                    return;
                }
                image.remove_asset(cx);
                if let Some(decoded) = decoded {
                    cx.drop_image(decoded, None);
                }
            });
        }
    }
    fn insert(&mut self, cx: &mut Context<Self>) {
        if self.text_pending {
            return;
        }
        if let Some(window) = self.selected {
            // The command and its acknowledgement each own the submitted text. The editor keeps
            // its buffer until success, and a changed buffer is never erased by a late reply.
            let text = self.text.read(cx).text().to_owned();
            if text.is_empty() {
                return;
            }
            self.text_pending = true;
            self.queue.push_back((
                Command::Text {
                    window,
                    text: text.clone(),
                },
                Some(text),
            ));
            self.poll(cx);
        }
    }
    fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        self.queue.push_back((command, None));
        self.poll(cx);
    }
    fn send_key(&mut self, cx: &mut Context<Self>) {
        if let Some(window) = self.selected {
            // The key is owned by the queued runtime request, once on submission.
            let key = self.key.read(cx).text().to_owned();
            if !key.is_empty() {
                self.send(Command::Key { window, key }, cx);
            }
        }
    }
    fn poll(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        if self.owner != model.current {
            // Retained independently of the model so late answers cannot enter another chat.
            self.owner = model.current.clone();
            self.windows.clear();
            self.selected = None;
            self.queue.clear();
            self.text_pending = false;
            self.error = None;
            self.error_action = false;
            self.retire(cx);
            if self.waiting {
                self.waiting = false;
                cx.emit(BenchEvent::Waiting);
            }
        }
        if self.busy {
            return;
        }
        let Some(owner) = self.owner.as_ref() else {
            return;
        };
        let (command, submitted_text) = if let Some(request) = self.queue.pop_front() {
            request
        } else {
            match self.selected {
                Some(window) if self.open && self.active => {
                    // Every poll path shares this deadline, including action completions and
                    // selection changes. Queued input above never waits for a capture slot.
                    let now = Instant::now();
                    if now < self.next_capture {
                        return;
                    }
                    self.next_capture = now + CAPTURE_INTERVAL;
                    (Command::Capture { window }, None)
                }
                _ => (Command::List, None),
            }
        };
        // A runtime request must own its target and engine while the UI remains interactive.
        let owner = owner.clone();
        let engine = Arc::clone(&self.model.read(cx).engine);
        let action = !matches!(command, Command::List | Command::Capture { .. });
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let answer = engine.bench_command(&owner, command).await;
            this.update(cx, |p, cx| {
                p.busy = false;
                if p.owner.as_ref() != Some(&owner) {
                    p.poll(cx);
                    return;
                }
                if submitted_text.is_some() {
                    p.text_pending = false;
                }
                match answer {
                    Ok(snapshot) => {
                        let capture = snapshot.frame.is_none() && p.open && p.active;
                        if action || !p.error_action {
                            p.error = None;
                            p.error_action = false;
                        }
                        if let Some(submitted) = submitted_text
                            && p.text.read(cx).text() == submitted
                        {
                            p.text
                                .update(cx, |field, cx| field.set_text(String::new(), cx));
                        }
                        p.accept(snapshot, cx);
                        if capture && p.selected.is_some() && p.queue.is_empty() {
                            p.poll(cx);
                        }
                    }
                    Err(error) => {
                        if action || !p.error_action {
                            p.error = Some(error);
                            p.error_action = action;
                        }
                        if !action {
                            // A failed capture can mean the window closed outside this panel.
                            p.selected = None;
                            p.retire(cx);
                        }
                    }
                }
                if !p.queue.is_empty() {
                    p.poll(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    fn accept(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.available = snapshot.available;
        self.windows = snapshot.windows;
        let waiting = self.windows.iter().any(|w| w.waiting);
        if waiting != self.waiting {
            self.waiting = waiting;
            cx.emit(BenchEvent::Waiting);
        }
        if !self.windows.iter().any(|w| Some(w.id) == self.selected) {
            self.selected = self
                .windows
                .iter()
                .filter(|w| w.waiting)
                .min_by_key(|w| u64::from(w.width) * u64::from(w.height))
                .or_else(|| {
                    self.windows.iter().max_by_key(|w| {
                        (
                            !w.title.is_empty(),
                            u64::from(w.width) * u64::from(w.height),
                        )
                    })
                })
                .map(|w| w.id);
            self.retire(cx);
        }
        if let Some(frame) = snapshot.frame
            && Some(frame.window) == self.selected
            && self.open
            && self.active
        {
            // GPUI requires an owned byte vector; one copy per capture, none during rendering.
            let image = Image::from_bytes(ImageFormat::Png, frame.png.as_ref().clone());
            if self
                .picture
                .as_ref()
                .is_none_or(|(_, _, _, old)| old.id() != image.id())
            {
                self.retire(cx);
                // GPUI's decoder and renderer share this latest image across threads.
                self.picture = Some((frame.window, frame.width, frame.height, Arc::new(image)));
            }
        }
    }
    fn point(&self, position: gpui::Point<Pixels>) -> Option<(u64, u32, u32)> {
        let (window, w, h, _) = self.picture.as_ref()?;
        let bounds = self.bounds.get();
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let scale = (width / *w as f32).min(height / *h as f32);
        if scale <= 0. {
            return None;
        }
        let x =
            (f32::from(position.x - bounds.origin.x) - (width - *w as f32 * scale) / 2.) / scale;
        let y =
            (f32::from(position.y - bounds.origin.y) - (height - *h as f32 * scale) / 2.) / scale;
        (x >= 0. && y >= 0. && x < *w as f32 && y < *h as f32)
            .then_some((*window, x as u32, y as u32))
    }
}
