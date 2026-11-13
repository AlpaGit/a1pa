//! Settings > Agents, the user's MCP servers (`alpaa_engine::user_mcp`), a card under their
//! title: each a row with where it was set up, how it is reached and its state, read off the UI
//! thread (the settings files of the CLIs, the `.mcp.json` of the conversation shown's folders)
//! when the page shows and after each change, starting none; each turned off or on again by its
//! switch, in a1pa's settings, shown at once and written off the UI thread. A file that does not
//! read is said.

use std::sync::Arc;

use alpaa_engine::user_mcp::{ServerView, State, said};
use alpaa_ui::{ActiveTheme, OneLine, StyledExt, Switch, TextSize};
use gpui::{AnyElement, Context, Div, IntoElement, ParentElement, SharedString, Styled, div};

use super::{Settings, rows};

impl Settings {
    /// Reads the servers again, off the UI thread, for the conversation shown.
    pub(super) fn read_mcp(&mut self, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        // Shared with the read, which outlives this call; the id copied for it.
        let (engine, id) = (Arc::clone(&m.engine), m.current.clone());
        self.mcp_read = Some(cx.spawn(async move |this, cx| {
            let list = cx
                .background_executor()
                .spawn(async move { engine.mcp_servers(id.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                this.mcp = Some(list);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Server `name` turned off or on again: shown at once, written off the UI thread (it reads
    /// the CLIs' settings, and stops the server if it runs), then the list read again.
    fn switch_mcp(&mut self, name: &str, off: bool, cx: &mut Context<Self>) {
        let Some(list) = self.mcp.as_mut() else {
            return;
        };
        // On again, it starts at its first use (the read that follows says better if not).
        if let Some(v) = list.servers.iter_mut().find(|v| v.name == name) {
            v.state = match off {
                true => State::Off,
                false => State::Waiting,
            };
        }
        // Shared with the write, which outlives this call; the ids copied for it.
        let engine = Arc::clone(&self.model.read(cx).engine);
        let (of, name) = (list.of.clone(), name.to_string());
        // One write after the other, in the user's order: each waits for the one before (owned
        // by it, never dropped), and the list read after the last shows the last.
        let before = self.mcp_write.take();
        self.mcp_write = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let list = cx
                .background_executor()
                .spawn(async move {
                    engine.set_mcp_off(of.as_deref(), &name, off);
                    engine.mcp_servers(of.as_deref())
                })
                .await;
            this.update(cx, |this, cx| {
                this.mcp = Some(list);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The servers' card, under its title: a row per server with its switch; while they are
    /// read, a file that does not read, or none found, a quiet line in its place. What they are
    /// in a line under the card, then the conversation whose folders were read.
    pub(super) fn render_mcp(&self, cx: &mut Context<Self>) -> Div {
        // Allocated: the card's rows, a few per frame.
        let mut parts: Vec<AnyElement> = Vec::new();
        let mut of = None;
        match &self.mcp {
            // Read in a moment: one quiet line holds the place.
            None => parts.push(rows::quiet(said::mcp_reading().into(), cx).into_any_element()),
            Some(list) => {
                // The conversation whose folders were read, when it has some: the one the list
                // is of.
                let m = self.model.read(cx);
                of = list
                    .of
                    .as_deref()
                    .and_then(|id| m.meta(id))
                    .filter(|meta| !meta.folders.is_empty())
                    // Allocated: the line's words, once per drawing.
                    .map(|meta| SharedString::from(said::of(Some(&meta.title))));
                for file in &list.unread {
                    // Allocated: the line's words, once per drawing.
                    let line = said::mcp_unread_file().replace("{file}", file);
                    parts.push(rows::quiet(line.into(), cx).into_any_element());
                }
                if list.servers.is_empty() {
                    parts.push(rows::quiet(said::mcp_none().into(), cx).into_any_element());
                }
                for v in &list.servers {
                    parts.push(self.mcp_row(v, cx).into_any_element());
                }
            }
        }
        rows::card(Some(said::mcp_title()), parts, cx)
            .child(rows::note(said::mcp_body(), cx))
            .children(of.map(|of| rows::note(of, cx)))
    }

    /// A server: its name, where it was set up and its state under it, how it is reached under
    /// that (its end, which tells it apart), and its switch on the right.
    fn mcp_row(&self, v: &ServerView, cx: &mut Context<Self>) -> Div {
        let off = v.state == State::Off;
        // Owned: the handler names the server it turns off or on.
        let name = v.name.clone();
        let switch = Switch::new(
            // Allocated: the switch's id, by the server's name (unique in the list), once per
            // drawing.
            SharedString::from(format!("mcp-switch-{}", v.name)),
            !off,
        )
        .tooltip(match off {
            true => said::mcp_turn_on(),
            false => said::mcp_turn_off(),
        })
        .on_toggle(cx.listener(move |this, _: &bool, _, cx| this.switch_mcp(&name, !off, cx)));
        // Copied: the font's name (a count) and the color of the address.
        let (mono, faint) = (cx.theme().font_mono.clone(), cx.theme().text_faint);
        let how = (!v.how.is_empty()).then(|| {
            div()
                .w_full()
                .flex()
                .font_family(mono)
                .text_scale(TextSize::Sm)
                .text_color(faint)
                // Its end tells it apart (the package, the address's path).
                // Copied: the line owns its text, once per drawing.
                .child(OneLine::new(SharedString::from(v.how.clone())).keep_end())
        });
        rows::row_owned(
            // Cloned: the row's own copy of the name.
            v.name.clone().into(),
            // Allocated: the line's words, once per drawing.
            Some(said::line(v).into()),
            switch,
            cx,
        )
        .children(how)
    }
}
