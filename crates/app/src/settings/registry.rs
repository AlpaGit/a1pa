//! The Agent Client Protocol's registry under the "Other agent" row (docs/CONNECTORS.md §1.4): a
//! quiet button reads it (one request, on that gesture only), then each agent it lists for this
//! computer, its name, version and what it says of itself, with "Add". A package starts by its
//! tool (`npx`, `uvx`); a program is fetched, checked and unpacked by the engine, its card saying
//! so meanwhile.

use alpaa_engine::agents::registry::Listed;
use alpaa_engine::providers::ProviderId;
use alpaa_ui::{ActiveTheme, Button, OneLine, StyledExt, TextSize, space};
use gpui::{
    Context, Div, InteractiveElement, ParentElement, SharedString, Styled, Task, div,
    prelude::FluentBuilder,
};

use super::Settings;
use crate::strings as s;

/// The registry as read so far.
#[derive(Default)]
pub(super) enum Registry {
    #[default]
    Unread,
    /// The read under way: kept, since a task let go of is stopped.
    Reading(#[allow(dead_code)] Task<()>),
    /// The list read, each agent with what it says of itself made plain once (AGENTS.md §4).
    Read(Vec<(Listed, Option<SharedString>)>),
    /// Why it could not be read, in the network's words.
    Failed(String),
}

impl Settings {
    /// Reads the registry (the user asked, here or from the palette).
    pub(crate) fn read_registry(&mut self, cx: &mut Context<Self>) {
        let read = self.model.read(cx).engine.registry();
        self.registry = Registry::Reading(cx.spawn(async move |this, cx| {
            let got = read.await;
            let _ = this.update(cx, |this, cx| {
                this.registry = match got {
                    Ok(list) => Registry::Read(
                        list.into_iter()
                            .map(|l| {
                                let about = l
                                    .about
                                    .as_deref()
                                    .map(|a| SharedString::from(alpaa_engine::words::plain(a)));
                                (l, about)
                            })
                            .collect(),
                    ),
                    Err(why) => Registry::Failed(why),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Adds agent `k` of the list read: its row keeps the place of the others until the page
    /// opens again (nothing moves under the pointer), the list stays open where it is.
    fn add_listed(&mut self, k: usize, cx: &mut Context<Self>) {
        let Registry::Read(list) = &self.registry else {
            return;
        };
        let Some((l, _)) = list.get(k) else {
            return;
        };
        // Copied: the engine keeps the agent it adds.
        let id = self.model.read(cx).engine.add_from_registry(l.clone());
        self.stay(ProviderId::OwnAgent(Some(id)), cx);
        cx.notify();
    }

    /// The registry's part of the "Other agent" panel.
    pub(super) fn render_registry(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let head = div().flex().items_center().gap(space::S2);
        match &self.registry {
            Registry::Unread => head.child(
                Button::new("registry-read", s::registry_read())
                    .ghost()
                    .small()
                    .tooltip(s::registry_read_tip())
                    .on_click(cx.listener(|this, _, _, cx| this.read_registry(cx))),
            ),
            // The button stays where it was, at work: nothing moves while the list comes.
            Registry::Reading(_) => head.child(
                Button::new("registry-read", s::registry_reading())
                    .ghost()
                    .small()
                    .busy(true),
            ),
            Registry::Failed(why) => head
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        // Allocated: the line with the network's words, while it shows.
                        .child(s::registry_failed().replace("{why}", why)),
                )
                .child(
                    Button::new("registry-again", s::registry_again())
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.read_registry(cx))),
                ),
            Registry::Read(list) if list.is_empty() => head.child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .child(s::registry_empty()),
            ),
            Registry::Read(list) => {
                let mut rows = div().flex().flex_col().gap(space::S1).child(
                    div()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(s::registry_title()),
                );
                for (k, (l, about)) in list.iter().enumerate() {
                    // A row's name for its hover, which shows its "Add" (one action at a time).
                    let group = SharedString::from(format!("registry-row-{k}"));
                    rows = rows.child(
                        div()
                            .id(("registry-row", k))
                            .group(group.clone())
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex()
                                            .gap(space::S2)
                                            .text_scale(TextSize::Md)
                                            .child(
                                                div()
                                                    .text_color(theme.text)
                                                    // Copied: the element keeps its name.
                                                    .child(l.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_color(theme.text_faint)
                                                    // Copied: the element keeps its version.
                                                    .child(l.version.clone()),
                                            ),
                                    )
                                    .when_some(about.as_ref(), |d, about| {
                                        d.child(
                                            div()
                                                .text_scale(TextSize::Sm)
                                                .text_color(theme.text_muted)
                                                // Shared: the element holds the words too.
                                                .child(OneLine::new(about.clone())),
                                        )
                                    }),
                            )
                            .child(
                                Button::new(("registry-add", k), s::acp_add())
                                    .ghost()
                                    .small()
                                    .reveal_on_hover(group)
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.add_listed(k, cx)),
                                    ),
                            ),
                    );
                }
                rows
            }
        }
    }
}
