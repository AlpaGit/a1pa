//! The commands typed at `/` at the start of the field (`alpaa_engine::slash`): a list above the
//! field that filters while the word is typed (the arrows move in it, Tab completes, Enter runs
//! the line chosen, Escape puts it away), the same registry as the terminal's and the phone's.
//! a1pa's own commands run in the window (`Workspace::run_slash`) and are never sent; a prompt
//! template goes as the user's message, expanded, on the model it asks for; a command of the
//! conversation's CLI goes to it as typed (`Engine::command_next`); anything else goes as typed.

use alpaa_engine::slash::{self, Cmd, Offered, Template, Typed};
use alpaa_ui::{ActiveTheme, OneLine, Popover, StyledExt, TextSize, radius, size, space};
use gpui::{
    AnyElement, App, AppContext, Context, Div, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Task, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use crate::actions::{CompleteItem, ConfirmItem, SelectNextItem, SelectPreviousItem};

/// Lines of the list shown at most; the others come into view as the arrows reach them.
const SHOWN: usize = 8;

/// Runs one of a1pa's commands with the words typed after it (the workspace holds what they
/// open).
pub type SlashHook = Option<Box<dyn Fn(Cmd, String, &mut Window, &mut App)>>;

/// The list's state for the field shown.
#[derive(Default)]
pub(super) struct SlashState {
    /// The line chosen.
    sel: usize,
    /// The field's words when Escape put the list away: it stays away while they do.
    hidden: Option<String>,
    /// The user's templates, read beside the UI thread when the list opens.
    templates: Vec<Template>,
    /// The field held a command's first word at the last change: the list was open.
    open: bool,
    /// The field has the focus (as of the last frame): the list shows, and takes Escape, only
    /// then.
    pub(super) focused: bool,
    /// The conversation the templates were read for.
    read_for: Option<String>,
    _read: Option<Task<()>>,
}

impl Composer {
    /// The list for the field shown, while a command's first word is typed (never in an edit,
    /// whose message may start with `/`).
    pub(super) fn slash_list(&self, cx: &App) -> Option<Vec<Offered>> {
        if self.editing.is_some() || !self.slash.focused {
            return None;
        }
        let field = self.input.read(cx).text();
        if self.slash.hidden.as_deref() == Some(field) {
            return None;
        }
        slash::offered(field, &self.slash.templates, self.slash_cli(cx)).filter(|l| !l.is_empty())
    }

    /// The commands of the shown conversation's CLI, as the list offers them.
    fn slash_cli<'a>(&self, cx: &'a App) -> slash::Cli<'a> {
        let m = self.model.read(cx);
        let Some(id) = self.draft_of.as_deref() else {
            return slash::Cli::NONE;
        };
        let pick = self.current_pick(cx);
        let view = pick.and_then(|p| m.connectors.iter().find(|c| c.config.id == p.connector));
        // The folders it works in: its CLI announces the user's and the folders' commands there.
        let folders = m.meta(id).map_or(&[][..], |meta| meta.folders.as_slice());
        slash::Cli::of(view, m.smart_of(id).0, folders)
    }

    /// The field typed: the list starts at its top; opened now (typed or pasted), the templates
    /// are read.
    pub(super) fn slash_typed(&mut self, cx: &mut Context<Self>) {
        self.slash.sel = 0;
        let field = self.input.read(cx).text();
        let open = field.starts_with('/') && !field.contains(char::is_whitespace);
        let opens = open && !self.slash.open;
        self.slash.open = open;
        // Another conversation's folders hold other templates: read again for this one.
        let elsewhere = open && self.slash.read_for != self.draft_of;
        if !opens && !elsewhere {
            return;
        }
        self.slash.hidden = None;
        // Copied: the conversation the read is for.
        self.slash.read_for = self.draft_of.clone();
        let m = self.model.read(cx);
        // Copied: the read runs on another thread, the folders and the config's place with it.
        let folders = self
            .draft_of
            .as_deref()
            .and_then(|id| m.meta(id))
            .map(|meta| meta.folders.clone())
            .unwrap_or_default();
        let config = m.engine.paths().config.clone();
        let read = cx.background_spawn(async move { slash::templates::of(&config, &folders) });
        self.slash._read = Some(cx.spawn(async move |this, cx| {
            let templates = read.await;
            this.update(cx, |this, cx| {
                this.slash.templates = templates;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Escape while the list shows: it goes away while the field keeps its words. True: it did.
    pub(super) fn hide_slash(&mut self, cx: &mut Context<Self>) -> bool {
        if self.slash_list(cx).is_none() {
            return false;
        }
        // Owned: the words the list stays away for.
        self.slash.hidden = Some(self.input.read(cx).text().to_string());
        cx.notify();
        true
    }

    /// The line chosen, completed in the field (Tab), and run when it takes no words (Enter).
    fn slash_choose(&mut self, run: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.slash_list(cx) else {
            return;
        };
        let chosen = &list[self.slash.sel.min(list.len() - 1)];
        let line = slash::completed(chosen);
        let complete = !line.ends_with(char::is_whitespace);
        self.slash.sel = 0;
        if run && complete {
            // The list stays away for the line it sends (the send reads it as typed).
            // Copied: the field takes one, the list keeps the other.
            self.slash.hidden = Some(line.clone());
            self.input.update(cx, |i, cx| i.set_text(line, cx));
            self.send(window, cx);
        } else {
            self.input.update(cx, |i, cx| i.set_text(line, cx));
        }
        cx.notify();
    }

    /// The main button while the list shows: what Enter does (the half typed word is never
    /// sent). True: the list took it.
    pub(super) fn slash_button(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.slash_list(cx).is_none() {
            return false;
        }
        self.slash_choose(true, window, cx);
        true
    }

    /// While the list shows, the field's arrows, Tab and Enter drive it.
    pub(super) fn slash_keys(&self, d: Div, cx: &mut Context<Self>) -> Div {
        d.on_action(cx.listener(|this, _: &SelectNextItem, _, cx| {
            let n = this.slash_list(cx).map_or(1, |l| l.len());
            this.slash.sel = (this.slash.sel + 1) % n;
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| {
            let n = this.slash_list(cx).map_or(1, |l| l.len());
            this.slash.sel = (this.slash.sel + n - 1) % n;
            cx.notify();
        }))
        .on_action(
            cx.listener(|this, _: &CompleteItem, window, cx| this.slash_choose(false, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &ConfirmItem, window, cx| this.slash_choose(true, window, cx)),
        )
    }

    /// What `text`, about to be sent from the field of conversation `id` (None: the empty
    /// screen, where a message makes one), sends: one of a1pa's
    /// commands runs instead (None: nothing is sent, the field emptied), a template is expanded
    /// (its model picked first), a `//` loses one `/`, and a command of the CLI is told to the
    /// engine before it goes as typed.
    pub(super) fn slash_take(
        &mut self,
        id: Option<&str>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        if self.editing.is_some() {
            return Some(text);
        }
        let (cmd, words) = match slash::typed(&text, &self.slash.templates) {
            Typed::Run(cmd, words) => (cmd, words.to_string()),
            Typed::Template { text, model } => {
                if let Some(model) = model {
                    self.pick_named(&model, cx);
                }
                return Some(text);
            }
            Typed::Send(std::borrow::Cow::Owned(text)) => return Some(text),
            Typed::Send(std::borrow::Cow::Borrowed(_)) => {
                if let Some(id) = id
                    && self.slash_cli(cx).runs(&text)
                {
                    self.model.read(cx).engine.command_next(id, &text);
                }
                return Some(text);
            }
        };
        self.input.update(cx, |i, cx| i.clear(cx));
        self.save_draft(cx);
        if let Some(f) = &self.on_slash {
            f(cmd, words, window, cx);
        }
        None
    }

    /// The model a template asks for, picked for the conversation: on its connector when it
    /// offers it, else on the first other that does; a name none offers changes nothing.
    fn pick_named(&mut self, model: &str, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        let current = self.current_pick(cx);
        let pick = slash::templates::pick_for(model, current.as_ref(), &m.connectors);
        if let Some(pick) = pick {
            self.pick_model(pick, cx);
        }
    }

    pub(super) fn render_slash(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let list = self.slash_list(cx)?;
        // Copied: the rows take their colors while the listeners borrow the context.
        let theme = cx.theme().clone();
        let sel = self.slash.sel.min(list.len() - 1);
        // As many lines as the room above the card holds (`SHOWN` at most), the one chosen
        // always among them: the list never covers the field.
        // The title bar stays clear too: its commands are never covered.
        let room = self.room_above().unwrap_or(size::CONTROL_MD * SHOWN as f32) - size::TITLEBAR;
        let fit = ((room - space::S2 * 2.) / size::CONTROL_MD).floor().max(1.) as usize;
        let fit = fit.clamp(1, SHOWN).min(list.len());
        let first = sel.saturating_sub(fit - 1);
        let mut col = Popover::new().width(size::PICKER_WIDTH);
        for (k, o) in list.into_iter().enumerate().skip(first).take(fit) {
            // Allocated: the line's id (by its kind and name, never its place), its name and its
            // tag, a few lines at most, while it shows.
            let id = SharedString::from(format!("slash-{:?}-{}", o.kind, o.name));
            let name = format!("/{}", o.name);
            let tag = slash::said::tag(&o.kind).map(SharedString::new);
            col = col.child(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .h(size::CONTROL_MD)
                    .px(space::S3)
                    .rounded(radius::SM)
                    .text_scale(TextSize::Md)
                    .cursor_pointer()
                    .when(k == sel, |d| d.bg(theme.bg_active))
                    .hover(|d| d.bg(theme.bg_hover))
                    .child(div().flex_none().text_color(theme.text).child(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            // Moved: the list is this frame's own.
                            .child(OneLine::new(o.about)),
                    )
                    .children(tag.map(|tag| {
                        div()
                            .flex_none()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(tag)
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.slash.sel = k;
                        this.slash_choose(true, window, cx);
                    })),
            );
        }
        Some(col.child(div().h(space::S1)).into_any_element())
    }
}

/// What a1pa's commands open in the composer, for the workspace (`Workspace::run_slash`).
impl Composer {
    /// `/model`: the list of models, its filter holding the words typed after it.
    pub fn slash_model(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_model_list(window, cx);
        if !words.is_empty() {
            self.picker_filter.update(cx, |f, cx| f.set_text(words, cx));
        }
    }

    /// `/effort`: the level named, if the model takes it; else the panel, where its levels are.
    pub fn slash_effort(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let named = self.current_pick(cx).and_then(|mut pick| {
            let m = self.model.read(cx);
            let view = m
                .connectors
                .iter()
                .find(|c| c.config.id == pick.connector)?;
            let offering = alpaa_engine::connect::Offering::of(view);
            let wanted = alpaa_engine::search::fold(words);
            let level = offering
                .efforts(&pick.model)
                .into_iter()
                .find(|e| alpaa_engine::search::fold(e) == wanted)?;
            // Copied: the pick owns its level.
            pick.effort = Some(level.to_string());
            Some(pick)
        });
        match named {
            Some(pick) => self.pick_model(pick, cx),
            None => self.open_picker(window, cx),
        }
    }

    /// `/mode` without a mode: the menu of the modes.
    pub fn slash_modes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mode_menu(window, cx);
    }

    /// `/quote`: the last reply quoted in the field.
    pub fn slash_quote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Copied: the reply's words leave the model's borrow before the field takes them.
        let reply = self
            .model
            .read(cx)
            .thread_of(self.draft_of.as_deref())
            .and_then(|t| {
                t.items.iter().rev().find_map(|i| match i {
                    crate::model::Item::Agent { text, .. } => Some(text.to_string()),
                    _ => None,
                })
            });
        if let Some(reply) = reply {
            self.quote(reply.trim(), window, cx);
        }
    }
}
