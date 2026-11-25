//! Browser choices keep their raw TOML values: a newer shape or unknown key survives a write.

use serde::{Deserialize, Serialize};

/// Percent-encode a search query without a URL parser or a second intermediate buffer.
pub fn search_query(text: &str) -> String {
    use std::fmt::Write as _;
    // Owned URL fragment, allocated once on address submission.
    let mut query = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                query.push(char::from(byte))
            }
            _ => {
                let _ = write!(query, "%{byte:02X}");
            }
        }
    }
    query
}

/// Copied with the configuration snapshot; values belong to that snapshot, not its file reader.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Preferences(pub Option<toml::Value>);

impl Preferences {
    pub fn is_default(&self) -> bool {
        self.0.is_none()
    }

    pub fn agents(&self) -> bool {
        self.get("agents")
            .and_then(toml::Value::as_bool)
            .unwrap_or(true)
    }
    /// Whether the user's own browser serves when it lets a1pa in (`user_browser = false`: the
    /// user set it aside, from the browser panel).
    pub fn user_browser(&self) -> bool {
        self.get("user_browser")
            .and_then(toml::Value::as_bool)
            .unwrap_or(true)
    }
    pub fn integrated_links(&self) -> bool {
        self.get("integrated_links")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
    }
    pub fn frame_rate(&self) -> u32 {
        if self.get("frame_rate").and_then(toml::Value::as_integer) == Some(60) {
            60
        } else {
            30
        }
    }
    pub fn record_clicks(&self) -> bool {
        self.get("record_clicks")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
    }
    pub fn record_keys(&self) -> bool {
        self.get("record_keys")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
    }
    pub fn set_frame_rate(&mut self, value: u32) {
        self.put(
            "frame_rate",
            (value == 60).then_some(toml::Value::Integer(60)),
        );
    }
    pub fn zoom(&self) -> f64 {
        self.get("zoom")
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|n| n as f64)))
            .filter(|n| n.is_finite() && (0.25..=5.).contains(n))
            .unwrap_or(1.)
    }
    pub fn viewport(&self) -> Option<(u32, u32)> {
        let value = self.get("viewport")?.as_array()?;
        let width = u32::try_from(value.first()?.as_integer()?)
            .ok()
            .filter(|n| *n > 0)?;
        let height = u32::try_from(value.get(1)?.as_integer()?)
            .ok()
            .filter(|n| *n > 0)?;
        Some((width, height))
    }
    pub fn set_viewport(&mut self, value: Option<(u32, u32)>) {
        self.put(
            "viewport",
            value.map(|(w, h)| {
                toml::Value::Array(vec![
                    toml::Value::Integer(i64::from(w)),
                    toml::Value::Integer(i64::from(h)),
                ])
            }),
        );
    }
    pub fn appearance(&self) -> &str {
        self.get("appearance")
            .and_then(toml::Value::as_str)
            .filter(|s| matches!(*s, "light" | "dark"))
            .unwrap_or("")
    }
    pub fn search(&self) -> &str {
        self.get("search")
            .and_then(toml::Value::as_str)
            .filter(|s| s.contains("%s"))
            .unwrap_or("https://duckduckgo.com/?q=%s")
    }

    fn get(&self, key: &str) -> Option<&toml::Value> {
        self.0.as_ref()?.as_table()?.get(key)
    }

    pub fn set_bool(&mut self, key: &str, value: bool, default: bool) {
        self.put(
            key,
            (value != default).then_some(toml::Value::Boolean(value)),
        );
    }

    pub fn set_zoom(&mut self, value: f64) {
        self.put("zoom", (value != 1.).then_some(toml::Value::Float(value)));
    }

    pub fn set_text(&mut self, key: &str, value: &str, default: &str) {
        // Owned by configuration until its next write; borrowed UI text cannot survive it.
        self.put(
            key,
            (value != default).then(|| toml::Value::String(value.to_owned())),
        );
    }

    fn put(&mut self, key: &str, value: Option<toml::Value>) {
        if let Some(value) = value {
            if !self.0.as_ref().is_some_and(toml::Value::is_table) {
                self.0 = Some(toml::Value::Table(toml::Table::new()));
            }
            if let Some(table) = self.0.as_mut().and_then(toml::Value::as_table_mut) {
                // One owned key per explicit preference edit; the table outlives this call.
                table.insert(key.to_owned(), value);
            }
        } else if let Some(table) = self.0.as_mut().and_then(toml::Value::as_table_mut) {
            table.remove(key);
            if table.is_empty() {
                self.0 = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editing_a_browser_choice_preserves_future_values_and_exact_dimensions() {
        let value: toml::Value =
            toml::from_str("zoom=1.5\nviewport=[1440,900]\nfuture='kept'\nagents='future-shape'")
                .unwrap();
        let mut prefs = Preferences(Some(value));
        assert!(prefs.agents());
        assert_eq!(prefs.zoom(), 1.5);
        assert_eq!(prefs.viewport(), Some((1440, 900)));
        prefs.set_bool("integrated_links", true, false);
        prefs.set_zoom(0.25);
        let again = Preferences(toml::Value::try_from(&prefs).ok());
        assert!(again.integrated_links());
        assert_eq!(again.zoom(), 0.25);
        assert_eq!(again.get("future").unwrap().as_str(), Some("kept"));
        assert_eq!(again.get("agents").unwrap().as_str(), Some("future-shape"));
    }
}
