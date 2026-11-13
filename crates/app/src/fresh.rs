//! Starting fresh with the key points (`alpaa_engine::fresh`), in a dialog above the thread: the
//! brief the conversation's model writes comes into an editable field as it is written (the caret,
//! a selection and the scroll stay where the user puts them); the user may change it, then "Start"
//! (Ctrl+Enter, Cmd+Enter on macOS) opens the new conversation with it. Typing while it is written
//! takes it over: the brief stops where it was. Escape stops a brief being written (what it wrote
//! stays) and closes otherwise, as the side question's does; closing (a click beside it, another
//! conversation) stops a brief being written; what the user typed stays with the window until the
//! dialog opens again (AGENTS.md §3: nothing typed is lost), and a brief written for the
//! conversation as it is now shows again without being asked twice. The dialog keeps its height:
//! what is written never moves its buttons. Its words are the engine's (`fresh::said`), the same
//! in every interface.

use alpaa_engine::fresh::{Brief, said as w};
use alpaa_ui::{
    ActiveTheme, Button, StyledExt, TextArea, TextAreaEvent, TextSize, radius, size, space,
};
use gpui::{
    AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    Pixels, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder,
};

use crate::model::{Change, Model};

pub enum FreshEvent {
    Dismiss,
    /// The new conversation, opened with the brief.
    Started(String),
    /// The failure is mended in the settings (a connector to add, to sign in again).
    Settings,
}

pub struct FreshView {
    model: Entity<Model>,
    /// The conversation it starts fresh from.
    id: String,
    input: Entity<TextArea>,
    /// The user typed in the field: what the engine tells no longer replaces it.
    typed: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<FreshEvent> for FreshView {}

/// The field's text size: its lines are counted in it.
const FIELD_TEXT: TextSize = TextSize::Md;

/// The dialog's height in a window `viewport` high: a palette's, within the window.
fn height_in(viewport: Pixels) -> Pixels {
    size::PALETTE_HEIGHT.min(viewport - size::PALETTE_TOP - space::S8)
}

/// The field's lines in a dialog `height` high: what its head (the title and two lines for what
/// happens or what to do), its margins and its foot leave.
fn lines_in(height: Pixels) -> usize {
    let head = space::S3 + TextSize::Sm.line_height() * 3. + space::S1 * 2.;
    let margins = space::S3 * 2. + space::S2 * 2.;
    let foot = size::ROW + space::S3;
    ((height - head - margins - foot) / FIELD_TEXT.line_height())
        .floor()
        .max(3.) as usize
}

impl FreshView {
    /// The dialog for conversation `id`; `kept`, what the user typed in it before it closed.
    pub fn new(
        model: Entity<Model>,
        id: String,
        kept: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lines = lines_in(height_in(window.viewport_size().height));
        let input = cx.new(|cx| {
            TextArea::new(window, cx)
                .text_size(FIELD_TEXT)
                .markdown(true)
                .min_lines(lines)
                .max_lines(lines)
                .submit_on_enter(false)
        });
        let subs = vec![
            cx.subscribe(
                &input,
                |this: &mut Self, _, ev: &TextAreaEvent, cx| match ev {
                    TextAreaEvent::Changed => this.took_over(cx),
                    TextAreaEvent::Submit => this.start(cx),
                    TextAreaEvent::Cancel if !this.escape(cx) => cx.emit(FreshEvent::Dismiss),
                    _ => {}
                },
            ),
            cx.subscribe(&model, |this: &mut Self, _, change: &Change, cx| {
                if matches!(change, Change::Brief(id) if *id == this.id) {
                    this.told(cx);
                }
            }),
            // The field fills what the dialog leaves it, as the window's height changes.
            cx.observe_window_bounds(window, |this, window, cx| {
                let lines = lines_in(height_in(window.viewport_size().height));
                this.input.update(cx, |i, cx| i.set_lines(lines, cx));
            }),
        ];
        let mut view = FreshView {
            model,
            id,
            input,
            typed: false,
            _subs: subs,
        };
        let count = view.count(cx);
        match kept {
            Some(text) => {
                view.typed = true;
                view.input.update(cx, |i, cx| i.set_text(text, cx));
            }
            // A brief being written, or written for the conversation as it is now, shows; any
            // other is asked now.
            None if view.brief(cx).is_some_and(|b| b.shows(count)) => view.told(cx),
            None => view.ask(cx),
        }
        view
    }

    pub fn focus(&self, window: &mut Window, cx: &gpui::App) {
        self.input.read(cx).focus(window);
    }

    /// The conversation it starts fresh from.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What the user typed in the field (None: only what the model wrote, if anything).
    pub fn typed<'a>(&self, cx: &'a gpui::App) -> Option<&'a str> {
        let text = self.input.read(cx).text();
        (self.typed && !text.trim().is_empty()).then_some(text)
    }

    /// Whether its brief is being written: closing the dialog stops it.
    pub fn writing(&self, cx: &gpui::App) -> bool {
        self.brief(cx).is_some_and(Brief::writing)
    }

    /// Escape: stops the brief being written, what it wrote kept in the field; whether it did
    /// (else Escape closes the dialog).
    pub fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.writing(cx) {
            return false;
        }
        // Stopped here at once, as the engine will say: a second Escape before its word closes.
        self.model.update(cx, |m, _| {
            m.engine.fresh_stop(&self.id);
            if let Some(b) = m.briefs.get_mut(&self.id) {
                b.apply(alpaa_engine::fresh::BriefUpdate::Failed(None));
            }
        });
        cx.notify();
        true
    }

    fn brief<'a>(&self, cx: &'a gpui::App) -> Option<&'a Brief> {
        self.model.read(cx).briefs.get(&self.id)
    }

    /// The conversation's messages now.
    fn count(&self, cx: &gpui::App) -> Option<u64> {
        self.model
            .read(cx)
            .threads
            .get(&self.id)
            .and_then(|t| t.count)
    }

    /// A brief asked for: the field empties, the model's words come into it.
    fn ask(&mut self, cx: &mut Context<Self>) {
        self.typed = false;
        self.input.update(cx, |i, cx| i.clear(cx));
        let at = self.count(cx);
        // The map keeps its key (an id, once per brief).
        let id = self.id.clone();
        self.model.update(cx, |m, _| {
            m.briefs.insert(id, Brief::asked(at));
        });
        self.model.read(cx).engine.fresh_brief(&self.id);
        cx.notify();
    }

    /// The engine told the brief: its words go into the field, unless the user typed there; the
    /// caret, a selection and the scroll stay where the user left them.
    fn told(&mut self, cx: &mut Context<Self>) {
        if !self.typed {
            // Copied: the field owns its text; once per word written, at most every 50 ms.
            let text = self.brief(cx).map(|b| b.text.clone());
            if let Some(text) = text.filter(|t| t != self.input.read(cx).text()) {
                self.input
                    .update(cx, |i, cx| i.set_text_following(text, cx));
            }
        }
        cx.notify();
    }

    /// The user typed: the field is theirs, a brief being written stops where it was.
    fn took_over(&mut self, cx: &mut Context<Self>) {
        if self.typed {
            return;
        }
        self.typed = true;
        if self.writing(cx) {
            self.model.read(cx).engine.fresh_stop(&self.id);
        }
        cx.notify();
    }

    /// "Start": the new conversation, opened with what the field holds.
    fn start(&mut self, cx: &mut Context<Self>) {
        // Owned: the brief travels to the engine.
        let text = self.input.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        let writing = self.writing(cx);
        let engine = &self.model.read(cx).engine;
        if writing {
            engine.fresh_stop(&self.id);
        }
        if let Some(meta) = engine.fresh_start(&self.id, text) {
            let id = self.id.as_str();
            self.model.update(cx, |m, _| m.briefs.remove(id));
            cx.emit(FreshEvent::Started(meta.id));
        }
    }
}

impl Render for FreshView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Copied: the theme's colors, read while the frame is built.
        let theme = cx.theme().clone();
        let height = height_in(window.viewport_size().height);
        let typed = self.typed && !self.input.read(cx).text().trim().is_empty();
        let (said, writing, mend, again) = match self.brief(cx) {
            Some(b) => (
                // A shared string for the frame: borrowed for the fixed sentences.
                b.said().map(SharedString::from),
                b.writing(),
                b.mend_in_settings(),
                b.again(typed),
            ),
            None => (None, false, false, !typed),
        };
        let empty = self.input.read(cx).text().trim().is_empty();
        // The conversation it starts from, named in the title.
        let title = self
            .model
            .read(cx)
            .meta(&self.id)
            .map(|m| m.title.trim())
            .filter(|t| !t.is_empty())
            .map_or(std::borrow::Cow::Borrowed(w::fresh_untitled()), |t| {
                std::borrow::Cow::Owned(alpaa_engine::words::plain(t))
            });
        // Allocated: the title's words, once per frame.
        let title = w::fresh_title().replace("{title}", &title);
        // Under the title: what is happening (the brief prepared, why none came), else what the
        // user can do with it; two lines always held, so nothing moves.
        let (line, line_color) = match said {
            Some(said) => (said, theme.text_muted),
            None => (SharedString::from(w::fresh_hint()), theme.text_faint),
        };
        let head = div()
            .px(space::S4)
            .pt(space::S3)
            .flex()
            .flex_col()
            .gap(space::S1)
            .text_scale(TextSize::Sm)
            .child(
                div()
                    .text_color(theme.text_muted)
                    .child(alpaa_ui::OneLine::new(title)),
            )
            .child(
                div()
                    .h(TextSize::Sm.line_height() * 2.)
                    .overflow_hidden()
                    .text_color(line_color)
                    .child(line),
            );
        let foot = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(space::S2)
            .px(space::S4)
            .pb(space::S3)
            .when(mend, |d| {
                d.child(
                    Button::new("fresh-settings", alpaa_engine::side::said::side_settings())
                        .ghost()
                        .small()
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(FreshEvent::Settings))),
                )
            })
            // With nothing to start from (none came, or stopped before a word), writing again is
            // the one thing to do: the main action, in Start's place.
            .when(again && !writing, |d| {
                let main = empty;
                d.child(
                    Button::new("fresh-again", w::fresh_again())
                        .variant(match main {
                            true => alpaa_ui::ButtonVariant::Primary,
                            false => alpaa_ui::ButtonVariant::Ghost,
                        })
                        .small()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.ask(cx);
                            this.focus(window, cx);
                        })),
                )
            })
            .when(!(empty && again && !writing), |d| {
                d.child(
                    Button::new("fresh-start", w::fresh_start())
                        .primary()
                        .small()
                        .shortcut("secondary-enter")
                        .disabled(empty)
                        .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
                )
            });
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
                    .id("fresh")
                    .key_context("Overlay Fresh")
                    .w(size::PALETTE_WIDTH)
                    .max_w_full()
                    .h(height)
                    .flex()
                    .flex_col()
                    .rounded(radius::LG)
                    .bg(theme.bg_raised)
                    .shadow(theme.floating_shadow())
                    .occlude()
                    .on_mouse_down_out(cx.listener(|_, e: &gpui::MouseDownEvent, _, cx| {
                        // A click on its field's context menu, drawn above it, is not one beside;
                        // nor one on the notice.
                        if !alpaa_ui::context_menu_open()
                            && !crate::clear::on_notice(e.position, cx)
                        {
                            cx.emit(FreshEvent::Dismiss)
                        }
                    }))
                    // The notice keeps out of it while it has room (`crate::clear`).
                    .relative()
                    .child(crate::clear::keep_clear(true))
                    .child(head)
                    .child(
                        div()
                            .id("fresh-field")
                            .flex_1()
                            .min_h_0()
                            .mx(space::S4)
                            .my(space::S3)
                            .px(space::S3)
                            .py(space::S2)
                            .rounded(radius::MD)
                            .bg(theme.bg_surface)
                            // Never drawn past its box.
                            .overflow_hidden()
                            // A click below the text still writes in the field.
                            .on_click(cx.listener(|this, _, window, cx| this.focus(window, cx)))
                            // A share of the field for this frame.
                            .child(self.input.clone()),
                    )
                    .child(foot),
            )
    }
}
