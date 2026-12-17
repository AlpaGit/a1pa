//! The "Disk space" card of the Conversations section: what a1pa keeps on the disk, by kind
//! (`alpaa_engine::purge::measure`), measured off the window's thread when the section shows,
//! at most once a minute; "Measuring…" until the first measure, the last one meanwhile after.

use std::time::{Duration, Instant};

use alpaa_engine::purge::{DiskKind, DiskUse};
use alpaa_ui::{ActiveTheme, StyledExt, TextSize};
use gpui::{AnyElement, Context, Div, IntoElement, ParentElement, SharedString, Styled, Task, div};

use super::{Settings, rows};
use crate::strings as s;

/// A measure younger than this is shown as it is when the section shows again.
const FRESH: Duration = Duration::from_secs(60);

/// The last measure, when it was made, and the one under way.
#[derive(Default)]
pub(super) struct Disk {
    last: Option<(DiskUse, Instant)>,
    measuring: Option<Task<()>>,
}

/// A kind's words.
fn label(kind: DiskKind) -> &'static str {
    match kind {
        DiskKind::Conversations => s::disk_conversations(),
        DiskKind::Trash => s::disk_trash(),
        DiskKind::Files => s::disk_files(),
        DiskKind::Search => s::disk_search(),
        DiskKind::Accounts => s::disk_accounts(),
        DiskKind::ClaudeSessions => s::disk_claude(),
        DiskKind::GoogleSessions => s::disk_google(),
        DiskKind::Browser => s::disk_browser(),
        DiskKind::Other => s::disk_other(),
    }
}

impl Settings {
    /// The disk measured again, unless a measure is under way or fresh.
    pub(super) fn measure_disk(&mut self, cx: &mut Context<Self>) {
        let fresh = self
            .disk
            .last
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() < FRESH);
        if fresh || self.disk.measuring.is_some() {
            return;
        }
        // Shared: the engine's handle, moved to the background task.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        self.disk.measuring = Some(cx.spawn(async move |this, cx| {
            let measured = cx
                .background_executor()
                .spawn(async move { engine.disk_use() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.disk.last = Some((measured, Instant::now()));
                this.disk.measuring = None;
                cx.notify();
            });
        }));
    }

    /// The card: a row per kind, the largest first, then the whole.
    pub(super) fn render_disk(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let value = |text: SharedString| {
            div()
                .text_scale(TextSize::Md)
                .text_color(theme.text_muted)
                .child(text)
        };
        // Allocated: the card's rows, a dozen at most, once per frame.
        let mut parts: Vec<AnyElement> = Vec::with_capacity(11);
        parts.push(
            div()
                .px(alpaa_ui::space::S4)
                .pt(alpaa_ui::space::S3)
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted)
                .child(s::disk_body())
                .into_any_element(),
        );
        match &self.disk.last {
            None => parts.push(rows::row(s::disk_measuring(), None, div(), cx).into_any_element()),
            Some((used, _)) => {
                for (kind, bytes) in &used.kinds {
                    parts.push(
                        rows::row(label(*kind), None, value(s::bytes(*bytes).into()), cx)
                            .into_any_element(),
                    );
                }
                parts.push(
                    rows::row(
                        s::disk_total(),
                        None,
                        value(s::bytes(used.total()).into()),
                        cx,
                    )
                    .into_any_element(),
                );
            }
        }
        rows::card(Some(s::disk_space()), parts, cx)
    }
}
