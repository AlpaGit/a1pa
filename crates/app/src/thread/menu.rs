//! A message's context menu: on a right click, where the pointer is; on Shift+F10 or the Menu
//! key, under the thread's cursor. What the press fell on comes first (the text selected, a code
//! block's code, a link, an image), then the message's own items (copy, edit, ask again).

use std::rc::Rc;
use std::sync::Arc;

use alpaa_memory::store::ImageId;
use alpaa_ui::markdown::LinkWay;
use alpaa_ui::{IconName, MenuEntry, MenuItem, Pointed, PointerMenu};
use gpui::{
    App, ClipboardItem, Context, Image, ImageFormat, Pixels, Point, SharedString, WeakEntity,
    Window,
};

use super::ThreadView;
use super::element_menu::{self, TextAction};
use crate::hooks::SelectionUse;
use crate::model::{Item, Model};
use crate::strings as s;

/// The menu open on a message: its first page, and the menu.
pub(super) struct MessageMenu {
    pub(super) first: u64,
    pub(super) menu: PointerMenu,
}

/// Whose message it is, for its own items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    User,
    Agent,
    Other,
}

/// An item of a message's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MessageAction {
    CopySelection,
    QuoteSelection,
    AskAside,
    SearchSelection,
    Element(TextAction),
    ViewImage,
    CopyImage,
    SaveImage,
    AttachImage,
    Copy,
    Edit,
    Regenerate,
    /// A fork of the conversation up to this message, included (`alpaa_engine::fork`).
    Fork,
    /// A report of another conversation: that conversation, opened.
    OpenSender,
    /// The reply's known command at this place (`Target::commands`), put in the field.
    PutCommand(usize),
    Separator,
}

/// The items of a message's menu, in their order: those of what the press fell on (a code
/// block, a link, an image), a separator, then the message's. `regenerate`: its question can be
/// asked again now (an agent's reply, no turn at work); `fork`: its conversation can be forked
/// up to it (no room).
pub(super) fn message_actions(
    shown: Shown,
    pointed: Option<&Pointed>,
    image: bool,
    regenerate: bool,
    fork: bool,
    commands: usize,
) -> Vec<MessageAction> {
    use MessageAction::*;
    // Built once per opening: a handful of items.
    let mut out = Vec::new();
    match pointed {
        Some(Pointed::Selection(_)) => {
            out.extend([CopySelection, QuoteSelection, AskAside, SearchSelection])
        }
        Some(pointed @ (Pointed::Code(_) | Pointed::Link(_))) => {
            out.extend(element_menu::actions(pointed).iter().copied().map(Element));
        }
        None if image => out.extend([ViewImage, CopyImage, SaveImage, AttachImage]),
        None => {}
    }
    if !out.is_empty() {
        out.push(Separator);
    }
    out.push(Copy);
    match shown {
        Shown::User => out.push(Edit),
        Shown::Agent if regenerate => out.push(Regenerate),
        Shown::Agent | Shown::Other => {}
    }
    if fork {
        out.push(Fork);
    }
    // The commands it writes, each put in the field from the keyboard as a click would.
    if commands > 0 {
        out.push(Separator);
        out.extend((0..commands).map(PutCommand));
    }
    out
}

/// What a menu's items act on, shared by their handlers.
struct Target {
    first: u64,
    text: SharedString,
    pointed: Option<Pointed>,
    /// The message's images and the one pressed.
    image: Option<(Arc<[ImageId]>, usize)>,
    question: Option<(u64, SharedString)>,
    /// A report of another conversation: its sender's id, and the words Copy gives (the line in
    /// the interface's language, then the report's words, never the header written for a model).
    report: Option<(String, String)>,
    view: WeakEntity<ThreadView>,
    model: gpui::Entity<Model>,
    /// The conversation the menu opened in: an image joined goes to its draft.
    conv: Option<String>,
    /// The known commands the reply writes (`Markdown::known_commands`).
    commands: Vec<String>,
}

impl ThreadView {
    /// Opens message `first`'s menu: at `at` (a right click there, what it fell on first),
    /// else under the message.
    pub(super) fn open_message_menu(
        &mut self,
        first: u64,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pointed = at.and_then(alpaa_ui::pointed);
        self.open_menu_on(first, at, pointed, window, cx);
    }

    /// Shift+F10, the Menu key, with text selected in a reply of the thread: that message's
    /// menu, the selection's items first. False when no reply here holds a selection.
    pub(super) fn open_selection_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(held) = alpaa_ui::markdown::held_selection(cx) else {
            return false;
        };
        let Some(first) = self
            .markdowns
            .shown()
            .find(|(_, md)| **md == held)
            .map(|(first, _)| first)
        else {
            return false;
        };
        let Some(text) = held.read(cx).selected_text() else {
            return false;
        };
        // Drawn under its message: the message comes into view.
        if let Some(ix) = self.rows.row_of(first) {
            self.list.scroll_to_reveal_item(ix);
        }
        self.open_menu_on(
            first,
            None,
            Some(Pointed::Selection(text.into())),
            window,
            cx,
        );
        true
    }

    fn open_menu_on(
        &mut self,
        first: u64,
        at: Option<Point<Pixels>>,
        pointed: Option<Pointed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.item(first, cx) else {
            return;
        };
        if let Some(open) = self.message_menu.take() {
            open.menu.close(window, cx);
        }
        let (shown, text, images) = match &item {
            Item::User { text, images, .. } => (Shown::User, text, Some(images)),
            Item::Agent { text, .. } => (Shown::Agent, text, None),
            Item::Other { text, .. } => (Shown::Other, text, None),
            Item::Steps { .. } => {
                // A turn's steps have no menu of their own; words selected in them (a call's
                // details, a file's changed lines) have theirs.
                if let (Some(at), Some(Pointed::Selection(words))) = (at, pointed) {
                    // Owned: the menu's items outlive this press.
                    self.open_words_menu(at, words.to_string(), window, cx);
                }
                return;
            }
        };
        let pressed = self.pointed_image.take();
        let image = match (at, pressed, images) {
            (Some(at), Some((was, k)), Some(images)) if was == at && k < images.len() => {
                Some((Arc::clone(images), k))
            }
            _ => None,
        };
        let running = self
            .model
            .read(cx)
            .thread_of(self.id.as_deref())
            .is_some_and(|t| t.running());
        let question = self.asked_before(first, cx).filter(|_| !running);
        // Copied: the menu's items outlive the reply's borrow (a few short commands).
        let commands = match shown {
            Shown::Agent => self
                .markdowns
                .get(first)
                .map(|md| md.read(cx).known_commands().to_vec())
                .unwrap_or_default(),
            Shown::User | Shown::Other => Vec::new(),
        };
        let fork = self
            .id
            .as_deref()
            .and_then(|id| self.model.read(cx).meta(id))
            .is_some_and(|m| alpaa_engine::fork::offered(m, None));
        let mut actions = message_actions(
            shown,
            pointed.as_ref(),
            image.is_some(),
            question.is_some(),
            fork,
            commands.len(),
        );
        let report = match &item {
            Item::Other { kind, text, .. } => {
                alpaa_engine::subchats::said::read(*kind, text).map(|r| {
                    let line = alpaa_engine::subchats::said::line(&r);
                    // Owned: the menu's handlers outlive the item.
                    let words = match r.body.trim() {
                        "" => line,
                        body => format!("{line}\n\n{body}"),
                    };
                    (r.id.to_string(), words)
                })
            }
            _ => None,
        };
        // A wake-up comes from the conversation itself: no sender to open.
        if report.as_ref().is_some_and(|(id, _)| !id.is_empty()) {
            actions.push(MessageAction::OpenSender);
        }
        let target = Arc::new(Target {
            first,
            // Shared, not copied: the items copy or edit it after the view has moved on.
            text: text.clone(),
            pointed,
            image,
            question,
            report,
            view: cx.entity().downgrade(),
            // Shared: the image items reach the model (its pictures, the draft's files).
            model: self.model.clone(),
            // Copied: the menu outlives the borrow of the view.
            conv: self.id.clone(),
            commands,
        });
        // The menu owns its items.
        let entries: Vec<MenuEntry> = actions.into_iter().map(|a| entry(a, &target)).collect();
        self.cursor = Some(first);
        self.message_menu = Some(MessageMenu {
            first,
            menu: PointerMenu::open(entries, at, window, cx, |this, window, cx| {
                this.close_message_menu(window, cx)
            }),
        });
        cx.notify();
    }

    /// The menu closes; the focus goes back where it was, unless what ran took it elsewhere
    /// (the composer, for an edit).
    pub(super) fn close_message_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.message_menu.take() {
            open.menu.close(window, cx);
        }
        cx.notify();
    }
}

/// One item of a message's menu, and what it does.
fn entry(action: MessageAction, target: &Arc<Target>) -> MenuEntry {
    use MessageAction::*;
    if let Element(action) = action {
        if let Some(Pointed::Code(text) | Pointed::Link(text)) = &target.pointed {
            // Shared: the entry survives the reply's borrow, without copying its text.
            let text = text.clone();
            // Weak handle: opening a link must not keep a closed thread alive.
            let view = target.view.clone();
            return element_menu::entry(action, text, false, move |url, window, cx| {
                super::commands::open_address(&view, url, LinkWay::Usual, window, cx)
            });
        }
        return MenuEntry::Separator;
    }
    if action == Separator {
        return MenuEntry::Separator;
    }
    if let PutCommand(k) = action {
        // Shared: the item's handler holds what the menu acts on.
        let t = Arc::clone(target);
        return MenuItem::new(s::menu_put_command())
            .icon(IconName::Terminal)
            // Copied: the item shows the command beside its words.
            .detail(target.commands.get(k).cloned().unwrap_or_default())
            .on_select(move |window, cx| run(action, &t, window, cx))
            .into();
    }
    // Beside the selection's own copy, the message's says what it copies.
    let selected = matches!(target.pointed, Some(Pointed::Selection(_)));
    let (label, icon): (&'static str, IconName) = match action {
        CopySelection => (s::copy(), IconName::Copy),
        QuoteSelection => (s::menu_quote(), IconName::TextQuote),
        AskAside => (s::menu_ask_aside(), IconName::Sparkles),
        SearchSelection => (s::menu_search_conversations(), IconName::Search),
        ViewImage => (s::menu_image_view(), IconName::Maximize),
        CopyImage => (s::menu_image_copy(), IconName::Copy),
        SaveImage => (s::menu_image_save(), IconName::Download),
        AttachImage => (s::menu_image_attach(), IconName::Paperclip),
        Copy if selected => (s::menu_copy_message(), IconName::Copy),
        Copy => (s::copy(), IconName::Copy),
        Edit => (s::edit(), IconName::Pencil),
        Regenerate => (s::regenerate(), IconName::RefreshCw),
        Fork => (
            alpaa_engine::fork::said::fork_through(),
            IconName::GitBranch,
        ),
        OpenSender => (
            alpaa_engine::subchats::said::subchat_open(),
            IconName::MessageSquare,
        ),
        Element(_) | PutCommand(_) | Separator => return MenuEntry::Separator,
    };
    // Shared: each item's handler holds what the menu acts on.
    let t = Arc::clone(target);
    MenuItem::new(label)
        .icon(icon)
        .on_select(move |window, cx| run(action, &t, window, cx))
        .into()
}

fn run(action: MessageAction, t: &Arc<Target>, window: &mut Window, cx: &mut App) {
    use MessageAction::*;
    match action {
        QuoteSelection | AskAside | SearchSelection => {
            let Some(Pointed::Selection(text)) = &t.pointed else {
                return;
            };
            let used = match action {
                QuoteSelection => SelectionUse::Quote,
                AskAside => SelectionUse::Ask,
                _ => SelectionUse::Search,
            };
            // Copied once, on the click: what takes it (the composer, a field) owns it.
            let text = text.to_string();
            // Called once no view is being updated: what it opens (the palette, the side question)
            // updates the thread in turn, which would then be updated twice at once (a crash).
            // Shared out of the thread for that call.
            let hook = t
                .view
                .read_with(cx, |this, _| this.on_selection.as_ref().map(Rc::clone))
                .ok()
                .flatten();
            if let Some(hook) = hook {
                window.defer(cx, move |window, cx| hook(used, text, window, cx));
            }
        }
        CopySelection => {
            if let Some(Pointed::Selection(text)) = &t.pointed {
                // Owned by the clipboard.
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
            }
        }
        Element(_) => {}
        ViewImage => {
            if let Some((ids, k)) = &t.image {
                // Allocated: the preview owns the ids of the message's images it goes through.
                let ids = ids.iter().map(alpaa_engine::files::hex).collect();
                t.model.update(cx, |m, cx| m.preview_among(ids, *k, cx));
            }
        }
        CopyImage | SaveImage | AttachImage => image_action(action, t, cx),
        Copy => {
            // Copied once, on the click: the clipboard owns its text; the key names the copy.
            let text = match &t.report {
                Some((_, words)) => words.clone(),
                None => t.text.to_string(),
            };
            let first = t.first;
            t.view
                .update(cx, |this, cx| {
                    this.copy(format!("copy-menu-{first}").into(), text, cx)
                })
                .ok();
        }
        Edit => {
            // Copied once, on the click: the edit owns the text it puts in the composer.
            let (first, text) = (t.first, t.text.to_string());
            t.view
                .update(cx, |this, cx| {
                    if let Some(f) = &this.on_edit {
                        f(first, text, window, cx);
                    }
                })
                .ok();
        }
        Regenerate => {
            if let Some((at, question)) = &t.question {
                // Copied once, on the click: the branch owns its question.
                let (at, question) = (*at, question.to_string());
                t.view
                    .update(cx, |this, cx| {
                        if let Some(f) = &this.on_regenerate {
                            f(at, question, window, cx);
                        }
                    })
                    .ok();
            }
        }
        Fork => {
            if let Some(id) = &t.conv {
                t.model.update(cx, |m, cx| m.fork(id, Some(t.first), cx));
            }
        }
        OpenSender => {
            if let Some((id, _)) = &t.report {
                // Copied once, on the click: the selection owns its id.
                let id = id.clone();
                t.model.update(cx, |m, cx| m.select(&id, cx));
            }
        }
        PutCommand(k) => {
            if let Some(command) = t.commands.get(k) {
                // Copied once, on the click: the field takes it.
                super::commands::put_command(&t.view, command.clone(), window, cx);
            }
        }
        Separator => {}
    }
}

/// An image's bytes read off the UI thread (the store is on disk), then copied, saved where the
/// user says, or joined to the draft.
fn image_action(action: MessageAction, t: &Arc<Target>, cx: &mut App) {
    let Some((ids, k)) = &t.image else { return };
    let Some(id) = ids.get(*k) else { return };
    let hex = alpaa_engine::files::hex(id);
    // Shared with the task that reads the file.
    let engine = Arc::clone(&t.model.read(cx).engine);
    // Shared: the draft takes the image (`AttachImage`).
    let model = t.model.clone();
    // Copied: the task outlives the menu.
    let conv = t.conv.clone();
    cx.spawn(async move |cx| {
        let read = cx
            .background_executor()
            .spawn(async move { engine.file(&hex) })
            .await;
        let Some(bytes) = read else { return };
        let mime = match alpaa_engine::files::sort(&bytes) {
            alpaa_engine::files::Sort::Image(mime) => mime,
            _ => return,
        };
        // Allocated: the name the image goes under, from its type.
        let name = format!("image.{}", alpaa_engine::files::ext_of_mime(mime));
        match action {
            MessageAction::CopyImage => {
                let Some(format) = ImageFormat::from_mime_type(mime) else {
                    return;
                };
                // Copied once: the clipboard owns its bytes.
                let image = Image::from_bytes(format, bytes.to_vec());
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&image)))
                    .ok();
            }
            MessageAction::SaveImage => {
                let folder = alpaa_engine::files::save_folder().unwrap_or_default();
                let Ok(chosen) = cx.update(|cx| cx.prompt_for_new_path(&folder, Some(&name)))
                else {
                    return;
                };
                if let Ok(Ok(Some(path))) = chosen.await {
                    cx.background_executor()
                        .spawn(async move {
                            if let Err(e) = std::fs::write(&path, &bytes) {
                                tracing::warn!("an image could not be saved: {e}");
                            }
                        })
                        .await;
                }
            }
            MessageAction::AttachImage => {
                let clip = alpaa_engine::clip::Clip::Image {
                    name,
                    // Copied once: the draft owns its bytes.
                    bytes: bytes.to_vec(),
                };
                model
                    .update(cx, |m, cx| m.join_in(conv, vec![clip], cx))
                    .ok();
            }
            _ => {}
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use MessageAction::*;
    use TextAction::{CopyCode, CopyLink, OpenLink};

    /// What the press fell on comes first, then the message's own items; a reply is asked again
    /// only when it can be, a user's message is edited.
    #[test]
    fn a_messages_menu_offers_what_was_pressed_then_its_own() {
        assert_eq!(
            message_actions(Shown::User, None, false, false, false, 0),
            vec![Copy, Edit]
        );
        // A conversation that can be forked is forked up to the message, after its own items.
        assert_eq!(
            message_actions(Shown::Agent, None, false, true, true, 1),
            vec![Copy, Regenerate, Fork, Separator, PutCommand(0)]
        );
        assert_eq!(
            message_actions(Shown::Agent, None, false, true, false, 0),
            vec![Copy, Regenerate]
        );
        assert_eq!(
            message_actions(Shown::Agent, None, false, false, false, 0),
            vec![Copy]
        );
        // The commands a reply writes, each put in the field, after its own items.
        assert_eq!(
            message_actions(Shown::Agent, None, false, true, false, 2),
            vec![Copy, Regenerate, Separator, PutCommand(0), PutCommand(1)]
        );
        let code = Pointed::Code("fn x() {}".into());
        assert_eq!(
            message_actions(Shown::Agent, Some(&code), false, true, false, 0),
            vec![Element(CopyCode), Separator, Copy, Regenerate]
        );
        let selection = Pointed::Selection("some words".into());
        assert_eq!(
            message_actions(Shown::Agent, Some(&selection), false, false, false, 0),
            vec![
                CopySelection,
                QuoteSelection,
                AskAside,
                SearchSelection,
                Separator,
                Copy
            ]
        );
        let link = Pointed::Link("https://example.org".into());
        assert_eq!(
            message_actions(Shown::Other, Some(&link), false, false, false, 0),
            vec![Element(OpenLink), Element(CopyLink), Separator, Copy]
        );
        assert_eq!(
            message_actions(Shown::User, None, true, false, false, 0),
            vec![
                ViewImage,
                CopyImage,
                SaveImage,
                AttachImage,
                Separator,
                Copy,
                Edit
            ]
        );
    }
}
