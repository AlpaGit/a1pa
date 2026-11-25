//! The reviews a1pa started after an agent's work in the Analytics' period
//! (`alpaa_engine::tally::Reviews`): how many, the findings their reviewers counted, and those an
//! answer addressed by changing files. Shown only when the period has any: it ends the page, so
//! nothing above it moves when it comes or goes.

use alpaa_engine::tally::said;
use alpaa_ui::{ActiveTheme, OneLine};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder};

use super::Spend;
use super::lists::{figure_row, section};

impl Spend {
    /// The period's reviews: a row for those started, their findings, those addressed; None when
    /// the period has none.
    pub(super) fn render_reviews(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = self.analytics.data.as_ref()?.reviews;
        if r.is_empty() {
            return None;
        }
        // The two colors drawn, copied out of the theme.
        let (text, faint) = {
            let t = cx.theme();
            (t.text, t.text_faint)
        };
        let row = |name: &'static str, about: Option<&'static str>, n: u64| {
            figure_row(
                div()
                    .flex()
                    .items_center()
                    .gap(alpaa_ui::space::S2)
                    .child(div().flex_shrink_0().text_color(text).child(name))
                    .when_some(about, |d, about| {
                        d.child(div().min_w_0().text_color(faint).child(OneLine::new(about)))
                    }),
                said::count(n),
                None,
                0,
                false,
                cx,
            )
        };
        Some(
            section(said::reviews_title(), cx)
                .child(row(said::reviews_started(), None, r.started))
                .child(row(said::reviews_findings(), None, r.findings))
                .child(row(
                    said::reviews_addressed(),
                    Some(said::reviews_addressed_about()),
                    r.addressed,
                ))
                .into_any_element(),
        )
    }
}
