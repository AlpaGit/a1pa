//! The commands a reply writes in inline code (`/review`): discreet links where the registry knows
//! them (item 16 of the third list of reprises), the same registry and the same templates the
//! field's `/` list reads (`alpaa_engine::slash`, `Model::templates_of`), and what the field
//! would run with them (`Model::slash_cli`). A click, Enter on the reply under the thread's cursor
//! (its last command), or the reply's menu (each command), puts the command in the composer's
//! field, never sent (`Composer::put_command`).

use std::rc::Rc;

use alpaa_engine::slash::Known;
use alpaa_ui::markdown::{COMMAND_LINK, Commands, LinkWay};
use gpui::{App, Context, Window};

use super::ThreadView;
use crate::hooks::SelectionUse;

/// What the replies of the conversation shown know of commands: as they were last told it
/// (shared with the question they ask), and that question.
#[derive(Default)]
pub(super) struct Offered {
    known: Rc<Known>,
    shared: Option<Commands>,
}

impl ThreadView {
    /// What the conversation shown offers, brought in step: its templates read when none were
    /// read for its folders as they are (off this thread; `Change::Templates` tells them), the
    /// replies drawn told when what it offers changed.
    pub(super) fn sync_commands(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.id.clone() {
            self.model
                .update(cx, |m, cx| m.read_templates(&id, false, cx));
        }
        self.tell_commands(cx);
    }

    /// The replies drawn learn what the conversation offers now, when it changed (compared,
    /// never copied: cheap on any change of the list or the connectors).
    pub(super) fn tell_commands(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.id.as_deref() else {
            return;
        };
        let known = {
            let m = self.model.read(cx);
            let (templates, cli) = (m.templates_of(id), m.slash_cli(id));
            if self.commands.shared.is_some() && self.commands.known.is(templates, cli) {
                return;
            }
            // Shared: kept here to compare, and by the question each reply asks.
            Rc::new(Known::new(templates, cli))
        };
        let asked = Rc::clone(&known);
        // Shared with every reply of the conversation.
        let shared: Commands = Rc::new(move |line: &str| asked.knows(line));
        self.commands.known = known;
        self.commands.shared = Some(Rc::clone(&shared));
        for (_, md) in self.markdowns.shown() {
            // Shared: the one question, held by each reply.
            let shared = Some(Rc::clone(&shared));
            md.update(cx, |md, cx| md.set_commands(shared, cx));
        }
    }

    /// What the replies of the conversation shown ask of their commands (shared with each).
    pub(super) fn commands_known(&self) -> Option<Commands> {
        self.commands.shared.as_ref().map(Rc::clone)
    }

    /// Enter on the reply under the cursor: its last known command goes to the field. Whether
    /// there was one.
    pub(super) fn cursor_command(
        &self,
        first: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(command) = self
            .markdowns
            .get(first)
            .and_then(|md| md.read(cx).known_commands().last().map(|c| c.to_string()))
        else {
            return false;
        };
        // Shared out of the thread for the call: it is being updated, never read it again here.
        if let Some(hook) = self.on_selection.as_ref().map(Rc::clone) {
            put(hook, command, window, cx);
        }
        true
    }
}

/// Where a reply's links go: a command to the composer's field, an address to a browser. The
/// thread by a weak handle: it is asked for its hook at the click.
pub(super) fn reply_link(
    thread: gpui::WeakEntity<ThreadView>,
) -> impl Fn(&str, LinkWay, &mut Window, &mut App) + 'static {
    move |url, way, window, cx| match url.strip_prefix(COMMAND_LINK) {
        // Owned: the field takes it.
        Some(command) => put_command(&thread, command.to_string(), window, cx),
        None => open_address(&thread, url, way, window, cx),
    }
}

/// A message's ordinary link follows the user's browser choice at the instant of the click; the
/// other way (a middle click, Cmd/Ctrl held) takes the other browser.
pub(super) fn open_address(
    thread: &gpui::WeakEntity<ThreadView>,
    url: &str,
    way: LinkWay,
    window: &mut Window,
    cx: &mut App,
) {
    let integrated = thread
        .read_with(cx, |t, cx| {
            t.model.read(cx).engine.config().browser.integrated_links()
        })
        .unwrap_or(false);
    if !way.shared_browser(integrated) {
        cx.open_url(url);
        return;
    }
    // Owned by a deferred callback, so the thread's click update has finished first.
    let url = url.to_owned();
    // A weak thread handle cannot keep a closed conversation alive.
    let thread = thread.clone();
    window.defer(cx, move |window, cx| {
        thread
            .update(cx, |t, cx| {
                if let Some(open) = &t.on_browser {
                    open(url, window, cx);
                }
            })
            .ok();
    });
}

/// Puts `command` in the composer's field, through the thread's hook, once no view is being
/// updated (what takes it updates the thread in turn).
pub(super) fn put_command(
    thread: &gpui::WeakEntity<ThreadView>,
    command: String,
    window: &mut Window,
    cx: &mut App,
) {
    // Shared out of the thread for that call.
    let hook = thread
        .read_with(cx, |this, _| this.on_selection.as_ref().map(Rc::clone))
        .ok()
        .flatten();
    if let Some(hook) = hook {
        put(hook, command, window, cx);
    }
}

/// Calls the thread's hook with `command`, once no view is being updated.
fn put(hook: crate::hooks::SelectionUser, command: String, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        hook(SelectionUse::Command, command, window, cx)
    });
}
