//! The Usage page's order, the same in every interface (docs/INTERFACE.md, "Analytics et
//! Usage"): the connectors grouped as the settings keep them (`providers::group`: Claude's, then
//! ChatGPT's, then Google's, a provider's accounts before its key), and within a group the account
//! whose week resets first, first; one whose week's reset is not known comes after them, in the
//! settings' order. Worked out by the engine with each list of connectors it sends: the page moves
//! only when a new list comes (a new read), never under the cursor between two.

use super::{ConnectorUsage, scope, stand_in, whole, window_length};
use crate::ConnectorView;

/// A week, the length of the window the page orders by (ms).
const WEEK: i64 = 7 * 24 * 3_600_000;

impl ConnectorUsage {
    /// When the account's week resets next: the live seven-day window of the scope its gauge
    /// stands for (`top_window`: the account's own, or a Google account's most loaded group).
    /// None: no such week, or its reset not told.
    pub fn week_reset(&self, now: i64) -> Option<i64> {
        // A limit's stand-in tells no group: the gauge's scope among the windows a read told.
        let (top, _) = self.top_where(now, |n| whole(n) && !stand_in(n))?;
        let group = scope(top);
        self.windows
            .iter()
            .filter(|(n, _)| scope(n) == group && !stand_in(n) && window_length(n) == Some(WEEK))
            .filter_map(|(_, w)| w.resets_at)
            .filter(|&at| at > now)
            .min()
    }
}

/// Numbers each connector's place on the Usage page, from 0 (`ConnectorView::usage_place`).
pub fn place(views: &mut [ConnectorView], now: i64) {
    // One key per connector, sorted with its index (which keeps the settings' order between
    // equals) so the views themselves stay in the settings' order, the one every other list
    // shows: a handful of keys, at each list sent.
    let mut keys: Vec<_> = views
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let week = v.usage.week_reset(now);
            (
                crate::providers::group_of(&v.config),
                week.is_none(),
                week,
                i,
            )
        })
        .collect();
    keys.sort_unstable();
    for (place, (.., i)) in keys.into_iter().enumerate() {
        views[i].usage_place = place;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const HOUR: i64 = 3_600_000;
    const NOW: i64 = 1_795_615_200_000;

    /// A connector of `kind` whose windows are `(name, used, hours to its reset)`.
    fn view(id: &str, kind: &str, windows: &[(&str, f32, i64)]) -> ConnectorView {
        let windows: serde_json::Map<_, _> = windows
            .iter()
            .map(|&(name, used, hours)| {
                let w = json!({"used": used, "resets_at": NOW + hours * HOUR, "seen_at": NOW});
                (name.to_string(), w)
            })
            .collect();
        serde_json::from_value(json!({"config": {"id": id, "kind": kind, "name": id},
            "link": "Connected", "usage": {"windows": windows}, "limited": null,
            "limited_models": {}}))
        .unwrap()
    }

    #[test]
    fn usage_lists_each_provider_by_the_week_that_resets_first() {
        let mut views = vec![
            // Listed apart from their provider's: grouped all the same, ChatGPT after Claude.
            view(
                "gpt-late",
                "chatgpt-account",
                &[("10080_minutes", 0.2, 144)],
            ),
            view(
                "claude-late",
                "anthropic-account",
                &[("seven_day", 0.9, 120)],
            ),
            // Its week's reset gone by: not known until the next read, after those it is.
            view(
                "claude-gone",
                "anthropic-account",
                &[("seven_day", 0.1, -24)],
            ),
            view(
                "claude-soon",
                "anthropic-account",
                &[("five_hour", 0.5, 2), ("seven_day", 0.3, 48)],
            ),
            // A family's week is not the account's.
            view(
                "claude-opus",
                "anthropic-account",
                &[("seven_day_opus", 0.9, 24)],
            ),
            view("key", "anthropic-api", &[]),
            view("gpt-soon", "chatgpt-account", &[("seven_day", 0.6, 24)]),
            // The week of the most loaded group: Claude and GPT's in 3 days, though Gemini's
            // resets tomorrow.
            view(
                "google-3p",
                "google-account",
                &[
                    ("five_hour_3p", 0.8, 2),
                    ("seven_day_3p", 0.1, 72),
                    ("five_hour_gemini", 0.1, 2),
                    ("seven_day_gemini", 0.1, 24),
                ],
            ),
            view(
                "google-gemini",
                "google-account",
                &[
                    ("five_hour_gemini", 0.7, 2),
                    ("seven_day_gemini", 0.1, 48),
                    ("seven_day_3p", 0.1, 24),
                ],
            ),
            // Equal resets keep the settings' order.
            view(
                "claude-tie",
                "anthropic-account",
                &[("seven_day", 0.2, 120)],
            ),
        ];
        place(&mut views, NOW);
        let mut order: Vec<_> = views
            .iter()
            .map(|v| (v.usage_place, v.config.id.as_str()))
            .collect();
        order.sort_unstable();
        let order: Vec<_> = order.into_iter().map(|(_, id)| id).collect();
        assert_eq!(
            order,
            [
                "claude-soon",
                "claude-late",
                "claude-tie",
                "claude-gone",
                "claude-opus",
                "key",
                "gpt-soon",
                "gpt-late",
                "google-gemini",
                "google-3p"
            ]
        );
        // The views themselves keep the settings' order.
        assert_eq!(views[0].config.id, "gpt-late");
    }
}
