//! Journal-backed tool details, parsed only when drawn for the first time or new pages arrive.
//! The activity summary keeps ids, not another copy of the logged arguments and results.

use std::cell::RefCell;
use std::collections::HashMap;

use alpaa_engine::lang::{self, Lang};
use alpaa_ui::{Button, IconName, Markdown, space};
use gpui::{AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Styled, div};

use super::{ThreadView, steps::Shown};
use crate::strings as s;

type Key = (u64, Option<(u64, u64)>, Lang);
/// Only the loaded conversation's calls that have actually been drawn own a rendering.
pub(super) type Cache = RefCell<HashMap<u64, (Key, Entity<Markdown>)>>;

impl ThreadView {
    pub(super) fn render_tool_details(&self, step: &Shown, cx: &mut Context<Self>) -> AnyElement {
        let first = step.input.0;
        // Memory calls default closed even within a mixed group; other tools default open.
        let open = step.memory == self.tool_toggles.contains(&first);
        div()
            .w_full()
            .min_w_0()
            .pl(space::S6)
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div().flex().child(
                    Button::new(
                        ("tool-details", first),
                        if open {
                            s::tool_details_hide()
                        } else {
                            s::tool_details_show()
                        },
                    )
                    .ghost()
                    .small()
                    .icon(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.tool_toggles.remove(&first) {
                            this.tool_toggles.insert(first);
                        }
                        if open {
                            // A hidden selection must not remain the target of Copy or Quote.
                            let selected = alpaa_ui::markdown::select::held(cx);
                            if this
                                .tool_details
                                .borrow()
                                .get(&first)
                                .is_some_and(|(_, md)| selected.as_ref() == Some(md))
                            {
                                alpaa_ui::markdown::clear_selection(cx);
                            }
                            this.tool_details.borrow_mut().remove(&first);
                        }
                        this.steps_changed(cx);
                    })),
                ),
            )
            .children(open.then(|| self.tool_body(step, cx)).flatten())
            .into_any_element()
    }

    fn tool_body(&self, step: &Shown, cx: &mut Context<Self>) -> Option<Entity<Markdown>> {
        let key = (step.input.1, step.output, lang::current());
        if let Some((was, md)) = self.tool_details.borrow().get(&step.input.0)
            && *was == key
        {
            // Shared entity: every frame uses the same parsed source.
            return Some(md.clone());
        }
        // Reuse the entity when a result arrives, so an input's selection stays with its text.
        let existing = self
            .tool_details
            .borrow()
            .get(&step.input.0)
            .map(|(_, md)| md.clone());
        let model = self.model.read(cx);
        let thread = model.thread_of(self.id.as_deref())?;
        // Owned only by this rendering: join the journal pages once, never at summary time.
        let mut source = String::new();
        for (title, span) in [
            (s::tool_input(), Some(step.input)),
            (s::tool_output(), step.output),
        ] {
            let Some((first, last)) = span else { continue };
            let pages = || {
                thread
                    .roots
                    .range(first..=last)
                    .map(|(_, root)| root.text.as_str())
            };
            // A fence longer than any backtick run across page boundaries keeps arbitrary tool
            // output literal, selectable and copyable with the existing code-block control.
            let mut run = 0;
            let mut most = 0;
            for c in pages().flat_map(str::chars) {
                run = if c == '`' { run + 1 } else { 0 };
                most = most.max(run);
            }
            // One small fence per section, reused at both ends instead of escaping the output.
            let fence = "`".repeat((most + 1).max(3));
            source.push_str(title);
            source.push_str("\n\n");
            source.push_str(&fence);
            source.push('\n');
            for page in pages() {
                source.push_str(page);
            }
            source.push('\n');
            source.push_str(&fence);
            source.push_str("\n\n");
        }
        let md = match existing {
            Some(md) => {
                md.update(cx, |md, cx| md.set_source(source, cx));
                md
            }
            None => cx.new(|_| Markdown::new(source)),
        };
        // Shared entity: the cache owns it between frames, the list draws the same instance.
        self.tool_details
            .borrow_mut()
            .insert(step.input.0, (key, md.clone()));
        Some(md)
    }
}
