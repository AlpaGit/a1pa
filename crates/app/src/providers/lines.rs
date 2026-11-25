//! A connector of a provider's row in one line: its name, where it stands (signed in as whom,
//! to sign in again, not installed), its plan, what a server or an agent adds; its usage on the
//! right, and under it the gauge of its fullest window.

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::providers::{said, signed};
use alpaa_engine::servers::Listing;
use alpaa_engine::{ConnectorView, Link};
use alpaa_ui::{ActiveTheme, Gauge, OneLine, StyledExt, TextSize, space};
use gpui::{App, Div, ParentElement, Styled, div, prelude::FluentBuilder};

use crate::strings as s;

/// The usage a connector shows: its fullest window and when it resets, else what it spent
/// today, else at its limit when it is back; empty when there is nothing to say.
fn usage_of(v: &ConnectorView, now: i64) -> String {
    // At its limit, when it reopens is what matters, not how much was used.
    if let Some(at) = v.limited.filter(|&at| at > now) {
        return s::limited_until().replace("{in}", &s::duration(at - now));
    }
    match v.usage.top_window(now) {
        Some((name, w)) => match w.resets_at {
            Some(at) => format!(
                "{} : {:.0} %, {} {}",
                s::window_label(name),
                w.used * 100.0,
                s::resets_in(),
                s::duration(at - now)
            ),
            None => format!("{} : {:.0} %", s::window_label(name), w.used * 100.0),
        },
        // With the share its faster speeds took, when they took some.
        None if v.usage.today_micros > 0 => {
            match v.usage.today_speed_micros.values().sum::<u64>() {
                0 => format!("{} {}", s::dollars(v.usage.today_micros), s::today()),
                fast => s::usage_today_fast()
                    .replace("{cost}", &s::dollars(v.usage.today_micros))
                    .replace("{fast}", &s::dollars(fast)),
            }
        }
        None => String::new(),
    }
}

/// What a server or an agent adds: its models counted, or why they could not be read.
fn listing(v: &ConnectorView) -> Option<String> {
    let count = match v.config.kind {
        ConnectorKind::Server => v.config.server.as_ref().map_or(0, |s| s.models.len()),
        ConnectorKind::Agent | ConnectorKind::GoogleAccount => {
            v.config.agent.as_ref().map_or(0, |a| a.models.len())
        }
        _ => return None,
    };
    let agent = v.config.kind.speaks_acp();
    Some(match &v.listing {
        Some(Listing::Reading) if agent => s::acp_reading().to_string(),
        Some(Listing::Reading) => s::server_reading().to_string(),
        Some(Listing::Failed(why)) if agent => s::acp_failed().replace("{why}", why),
        Some(Listing::Failed(why)) => s::server_failed().replace("{why}", why),
        // a1pa's own words for it, in the language of the moment.
        Some(other) => other.said().unwrap_or_default(),
        // A missing program says it already.
        None if v.link == Link::Missing => return None,
        None => s::server_models(count),
    })
}

/// A connector in one line, its usage on the right, its gauge under it. Its name is left out
/// when it is its row's (`row_name`): the row says it already. Signed in as another account of
/// `views`, it names it (an opened card passes none: it says so on a line of its own). None:
/// nothing to say of it (the demo's, a key not used yet named like its row).
pub fn connector_line(
    v: &ConnectorView,
    views: &[ConnectorView],
    row_name: &str,
    now: i64,
    signing_in: bool,
    cx: &App,
) -> Option<Div> {
    let theme = cx.theme();
    let plan = v.usage.plan.as_deref().map(s::plan_label);
    // The facts joined in one sentence, built for the frame: a few words.
    let name = (v.config.name != row_name).then(|| v.config.name.clone());
    let twin = signed::twin(v, views);
    // Built for the frame, like the other facts: a few words.
    let same = twin
        .as_ref()
        .map(|t| signed::same_as_fact().replace("{name}", &t.other.config.name));
    let facts: Vec<String> = [
        name,
        Some(said::standing(v, signing_in)),
        same,
        plan,
        listing(v),
    ]
    .into_iter()
    .flatten()
    .filter(|f| !f.is_empty())
    .collect();
    // Its program being fetched is under way, not a need.
    // What needs the user: a sign-in, a program missing or not fetched; one under way does not.
    let busy = matches!(
        v.listing,
        Some(Listing::Reading | Listing::Fetching(_) | Listing::Unpacking)
    );
    let failed = matches!(
        v.listing,
        Some(Listing::Missing | Listing::Unfetched(_) | Listing::SignIn | Listing::NoTerminal)
    );
    // The one of two accounts signed in as one that signs in again needs the user too.
    let needs = (matches!(v.link, Link::Disconnected | Link::Missing)
        || failed
        || twin.is_some_and(|t| t.fix))
        && !signing_in
        && !busy
        && !v.apart;
    let usage = usage_of(v, now);
    let gauge = v.usage.top_window(now).map(|(_, w)| w.used);
    if facts.is_empty() && usage.is_empty() && gauge.is_none() {
        return None;
    }
    let line = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(space::S1)
        .child(
            div()
                .flex()
                .items_center()
                .gap(space::S3)
                .text_scale(TextSize::Sm)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .text_color(if needs {
                            theme.warning
                        } else {
                            theme.text_muted
                        })
                        .child(OneLine::new(facts.join(", "))),
                )
                .when(!usage.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .text_color(theme.text_faint)
                            .child(OneLine::new(usage).fixed()),
                    )
                }),
        )
        .when_some(gauge, |d, used| d.child(Gauge::new(used).warn_at(0.9)));
    Some(line)
}
