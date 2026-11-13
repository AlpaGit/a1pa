//! The composer's microphone (`crate::dictation`): a click, Alt+D (Ctrl+D on macOS, where
//! Option+D types a character) or the palette listens; again, or Enter, writes what was said at
//! the caret (Enter again while it is written sends the message once it is in); Escape drops
//! it. With no model here yet, an offer floats over the card: the model
//! recommended for the language, its size, one click to fetch it (its only network call), or the
//! settings to choose another. The line under the composer says where it is.

use alpaa_engine::dictation::{Failure, store::FetchError};

use crate::dictation::Trouble;
use alpaa_ui::{
    ActiveTheme, Button, IconButton, IconName, Popover, StyledExt, TextSize, size, space,
};
use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement, SharedString, Styled, Window, div,
};

use super::Composer;
use crate::strings as s;

/// The keys that dictate, as the keymap binds them.
#[cfg(not(target_os = "macos"))]
pub const DICTATE_KEYS: &str = "alt-d";
#[cfg(target_os = "macos")]
pub const DICTATE_KEYS: &str = "ctrl-d";

impl Composer {
    /// The projects' names of the conversation shown: hints to the model.
    fn project_names(&self, cx: &App) -> Vec<String> {
        let model = self.model.read(cx);
        let Some(meta) = self.draft_of.as_deref().and_then(|id| model.meta(id)) else {
            return Vec::new();
        };
        // Owned: a few names, handed to the dictation's thread.
        meta.folders
            .iter()
            .filter_map(|f| f.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .collect()
    }

    /// The microphone: listens, or writes what was heard.
    pub fn dictate(&mut self, cx: &mut Context<Self>) {
        let projects = self.project_names(cx);
        let pane = self.pane;
        // A handle of the window's dictation, updated once the model's borrow ends.
        let dictating = self.model.read(cx).dictating.clone();
        dictating.update(cx, |d, cx| d.toggle(pane, projects, cx));
    }

    /// Whether this composer listens.
    pub(super) fn listening(&self, cx: &App) -> bool {
        self.model
            .read(cx)
            .dictating
            .read(cx)
            .listening_in(self.pane)
    }

    /// Enter while this composer's words are written: the message goes once they are in.
    pub(super) fn send_when_written(&mut self, cx: &mut Context<Self>) -> bool {
        let pane = self.pane;
        let dictating = self.model.read(cx).dictating.clone();
        let held = dictating.update(cx, |d, _| d.send_when_written(pane));
        // The cards it answers are decided now, as Enter was pressed.
        if held && let Some(id) = self.draft_of.as_deref() {
            self.model.update(cx, |m, _| m.decide_answer(id));
        }
        held
    }

    /// Enter while it listens: what was said is written, nothing is sent.
    pub(super) fn finish_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.listening(cx) {
            return false;
        }
        let projects = self.project_names(cx);
        let dictating = self.model.read(cx).dictating.clone();
        dictating.update(cx, |d, cx| d.finish(projects, cx));
        true
    }

    /// Escape while it listens, or while its offer shows: dropped. Whether there was one.
    pub(super) fn cancel_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        let dictating = self.model.read(cx).dictating.clone();
        let pane = self.pane;
        if dictating.read(cx).writing_in(pane) {
            dictating.update(cx, |d, cx| d.abandon(pane, cx));
            return true;
        }
        if !dictating.read(cx).open_in(pane) {
            return false;
        }
        dictating.update(cx, |d, cx| d.cancel(cx));
        true
    }

    /// Whether Escape passes the offer by for the turn that runs here: Stop works at once,
    /// always, and the offer stays.
    pub(super) fn offer_yields_escape(&self, cx: &Context<Self>) -> bool {
        let model = self.model.read(cx);
        let d = model.dictating.read(cx);
        !d.listening_in(self.pane)
            && !d.writing_in(self.pane)
            && model
                .thread_of(self.draft_of.as_deref())
                .is_some_and(|t| t.running())
    }

    /// What was said, written at the caret, a space before it when it follows a word. The focus
    /// stays where it is (the user may type elsewhere meanwhile); with none, it comes here.
    pub(super) fn write_heard(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.field_text(cx);
        let glued = field
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace());
        // Allocated: the words with their space, once per dictation.
        let words = if glued {
            format!(" {text}")
        } else {
            text.to_string()
        };
        if window.focused(cx).is_none() {
            self.focus(window, cx);
        }
        self.input.update(cx, |i, cx| i.insert(&words, cx));
    }

    /// The microphone's button, beside the main one; while it listens, the button that drops
    /// what was heard (the main button writes it).
    pub(super) fn render_mic(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        if self.listening(cx) {
            return IconButton::new("dictate", IconName::X, s::dictation_cancel())
                .shortcut("escape")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_dictation(cx);
                }));
        }
        IconButton::new("dictate", IconName::Mic, s::dictate())
            .shortcut(DICTATE_KEYS)
            .on_click(cx.listener(|this, _, _, cx| this.dictate(cx)))
    }

    /// The sign that sound comes, before the line under the composer while it listens: a few
    /// bars, one per reading of the microphone, the newest last, each as tall as the sound was
    /// loud (a whisper low, a voice near the top). Their box keeps its size: nothing moves.
    pub(super) fn level_meter(&self, cx: &App) -> Option<AnyElement> {
        let d = self.model.read(cx).dictating.read(cx);
        let listening = d.listening_in(self.pane);
        // While what was said is written, the bars stay, low: the words beside them stay put.
        if !listening && !d.writing_in(self.pane) {
            return None;
        }
        let theme = cx.theme();
        let (lit, dim) = (
            theme.text_muted,
            theme.text_faint.opacity(alpaa_ui::opacity::DISABLED),
        );
        Some(
            div()
                .flex()
                .items_center()
                .gap(size::MARK_GAP)
                .h(size::METER)
                .children(d.levels.iter().map(move |&level| {
                    let h = if listening {
                        alpaa_engine::dictation::mic::bar(level)
                    } else {
                        0.0
                    };
                    div()
                        .w(size::METER_BAR)
                        .rounded_full()
                        .h(size::METER_BAR + (size::METER - size::METER_BAR) * h)
                        .bg(if h > 0.05 { lit } else { dim })
                }))
                .into_any_element(),
        )
    }

    /// The line under the composer while the user speaks here, or the words are written.
    pub(super) fn dictation_status(&self, cx: &App) -> Option<SharedString> {
        let d = self.model.read(cx).dictating.read(cx);
        if d.listening_in(self.pane) {
            return Some(s::dictation_listening().into());
        }
        if d.writing_in(self.pane) {
            return Some(s::dictation_writing().into());
        }
        None
    }

    /// What dictation has to say here once it is done: a failure, a model coming, nothing
    /// heard. It gives way to what the conversation itself says.
    pub(super) fn dictation_note(&self, cx: &App) -> Option<SharedString> {
        let d = self.model.read(cx).dictating.read(cx);
        let here = Some(self.pane);
        if let Some((pane, trouble)) = &d.failed
            && pane.is_none_or(|p| p == self.pane)
            && let Some(line) = failed(trouble)
        {
            return Some(line.into());
        }
        if let Some(&(got, of)) = d.fetching.values().next() {
            let pct = (got.saturating_mul(100) / of.max(1)).min(100);
            // Allocated: the line's words, once per frame while a model comes.
            return Some(
                s::dictation_fetching()
                    .replace("{pct}", &pct.to_string())
                    .into(),
            );
        }
        (d.nothing == here).then(|| s::dictation_heard_nothing().into())
    }

    /// The offer to fetch a model, floating over the card, when this composer asked.
    pub(super) fn render_dictation_offer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (pane, m) = self.model.read(cx).dictating.read(cx).offer?;
        if pane != self.pane {
            return None;
        }
        let theme = cx.theme().clone();
        let size = s::bytes(m.size);
        // Allocated: the offer's words, while it shows.
        let words = s::dictation_offer()
            .replace("{model}", &m.name)
            .replace("{size}", &size);
        let id = m.id.as_str();
        Some(
            Popover::new()
                .width(alpaa_ui::size::PICKER_WIDTH)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::S3)
                        .p(space::S3)
                        .child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_muted)
                                .child(words),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(space::S2)
                                .child(
                                    Button::new("dictation-other", s::dictation_other_model())
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cancel_dictation(cx);
                                            window.dispatch_action(
                                                Box::new(crate::actions::DictationSettings),
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("dictation-fetch", s::dictation_fetch())
                                        .small()
                                        .shortcut(DICTATE_KEYS)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let dictating = this.model.read(cx).dictating.clone();
                                            dictating.update(cx, |d, cx| d.fetch(id, cx));
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// What went wrong, in a line (a stop the user asked says nothing).
fn failed(t: &Trouble) -> Option<String> {
    // Owned: the line's words, once per frame while it shows.
    Some(match t {
        Trouble::Dictation(Failure::NoMicrophone) => s::dictation_no_mic().to_string(),
        Trouble::Dictation(Failure::Microphone(why)) => {
            s::dictation_mic_failed().replace("{why}", why)
        }
        Trouble::Dictation(Failure::Model(why)) => {
            s::dictation_model_failed().replace("{why}", why)
        }
        Trouble::Dictation(Failure::Stopped) => s::dictation_stopped().to_string(),
        Trouble::Dictation(Failure::Unstarted(why)) => {
            s::dictation_unstarted().replace("{why}", why)
        }
        Trouble::Fetch(FetchError::Fingerprint) => s::dictation_fetch_bad().to_string(),
        Trouble::Fetch(FetchError::Network(why)) => {
            s::dictation_fetch_failed().replace("{why}", why)
        }
        Trouble::Fetch(FetchError::Disk(why)) => s::dictation_disk_failed().replace("{why}", why),
        Trouble::Fetch(FetchError::Stopped) => return None,
    })
}
