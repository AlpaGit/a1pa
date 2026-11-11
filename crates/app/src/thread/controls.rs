//! The small controls beside a message: copy (its Markdown, a check for a moment after) and the
//! versions of an edited message; and the same from the palette, for the message under the
//! cursor (else the newest).

use alpaa_ui::{ActiveTheme, IconButton, IconName, StyledExt, TextSize, space};
use gpui::{App, Context, IntoElement, ParentElement, SharedString, Styled, div};

use super::ThreadView;
use crate::model::Item;
use crate::strings as s;

impl ThreadView {
    /// Copies a text and says so on the button for a moment.
    pub(super) fn copy(&mut self, key: SharedString, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.copied = Some(key);
        self._copied_reset = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::clock::COPIED_FOR)
                .await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(super) fn copy_button(
        &self,
        key: SharedString,
        group: SharedString,
        text: SharedString,
        cx: &mut Context<Self>,
    ) -> IconButton {
        let done = self.copied.as_ref() == Some(&key);
        let (icon, label) = if done {
            (IconName::Check, s::copied())
        } else {
            (IconName::Copy, s::copy())
        };
        IconButton::new(key.clone(), icon, label)
            .reveal_on_hover(group)
            .on_click(
                cx.listener(move |this, _, _, cx| this.copy(key.clone(), text.to_string(), cx)),
            )
    }

    /// The message the palette acts on: the one under the cursor, else the newest one; its first
    /// page and its text (shared with the item, not copied).
    fn aimed(&self, cx: &App) -> Option<(u64, SharedString)> {
        let thread = self.model.read(cx).thread_of(self.id.as_deref())?;
        let of = |i: &Item| match i {
            Item::User { first, text, .. } | Item::Agent { first, text } => {
                Some((*first, text.clone()))
            }
            _ => None,
        };
        self.cursor
            .and_then(|c| thread.items.iter().find(|i| i.first() == c))
            .and_then(of)
            .or_else(|| thread.items.iter().rev().find_map(of))
    }

    /// From the palette: that message copied.
    pub fn copy_aimed(&mut self, cx: &mut Context<Self>) {
        if let Some((first, text)) = self.aimed(cx) {
            // Copied once: the clipboard owns its text; the key names the copy.
            self.copy(format!("copy-menu-{first}").into(), text.to_string(), cx);
        }
    }

    /// From the palette: the conversation holding that message's version before it (`older`)
    /// or after it, for the workspace to open. A message without versions gives its nearest
    /// older one that has some, else the newest one that has some.
    pub fn version_to(&mut self, older: bool, cx: &mut Context<Self>) -> Option<String> {
        let firsts: Vec<u64> = {
            let thread = self.model.read(cx).thread_of(self.id.as_deref())?;
            // The items' first pages, newest first: a few hundred numbers at most.
            thread.items.iter().rev().map(|i| i.first()).collect()
        };
        let aimed = self.aimed(cx).map(|(first, _)| first);
        let from = aimed
            .and_then(|a| firsts.iter().position(|&f| f == a))
            .unwrap_or(0);
        let mut candidates = firsts[from..].iter().chain(firsts[..from].iter());
        let (shown, all) = candidates.find_map(|&first| self.versions_of(first))?;
        let to = if older {
            shown.checked_sub(1)?
        } else {
            shown + 1
        };
        // Owned: the workspace opens it once this borrow of the thread ends.
        all.get(to).cloned()
    }

    /// "‹ 2/3 ›" under an edited message: its other versions are other branches.
    pub(super) fn render_versions(
        &self,
        first: u64,
        shown: usize,
        all: Vec<String>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.theme().clone();
        let n = all.len();
        let open = |to: Option<String>| {
            cx.listener(
                move |this: &mut ThreadView, _: &gpui::ClickEvent, window, cx| {
                    if let (Some(id), Some(f)) = (to.clone(), &this.on_open) {
                        f(id, window, cx);
                    }
                },
            )
        };
        let prev = shown.checked_sub(1).and_then(|k| all.get(k).cloned());
        let next = all.get(shown + 1).cloned();
        div()
            .flex()
            .items_center()
            .gap(space::S1)
            .text_scale(TextSize::Xs)
            .text_color(theme.text_faint)
            .child(
                IconButton::new(
                    ("version-prev", first as usize),
                    IconName::ChevronLeft,
                    s::previous_branch(),
                )
                .disabled(prev.is_none())
                .on_click(open(prev)),
            )
            .child(
                s::version()
                    .replace("{k}", &(shown + 1).to_string())
                    .replace("{n}", &n.to_string()),
            )
            .child(
                IconButton::new(
                    ("version-next", first as usize),
                    IconName::ChevronRight,
                    s::next_branch(),
                )
                .disabled(next.is_none())
                .on_click(open(next)),
            )
            .into_any_element()
    }
}
