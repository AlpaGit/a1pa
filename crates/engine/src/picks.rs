//! Favorite and hidden models, as the picker orders them: in each connector, the models starred
//! first (the latest starred on top), then the others in the connector's order; the hidden ones
//! are left out, and come back from the settings. Kept in the settings file by
//! `connector/model` (`Config::favorite_models`, `Config::hidden_models`): nothing written while
//! none is starred or hidden.

use crate::Engine;
use crate::config::Config;

/// How the settings name a model of a connector.
pub fn model_key(connector: &str, model: &str) -> String {
    format!("{connector}/{model}")
}

/// A key back to its connector and model.
pub fn split_key(key: &str) -> Option<(&str, &str)> {
    key.split_once('/')
}

/// The models of `connector` as the picker lists them: starred first, the latest starred on
/// top, then the others in `models`' order; hidden ones left out.
pub fn ordered<'a>(connector: &str, models: &[&'a str], cfg: &Config) -> Vec<&'a str> {
    let key = |m: &str| model_key(connector, m);
    let star = |m: &str| cfg.favorite_models.iter().position(|k| *k == key(m));
    let mut shown: Vec<&'a str> = models
        .iter()
        .copied()
        .filter(|m| !cfg.hidden_models.contains(&key(m)))
        .collect();
    // Stable: the others keep the connector's order, after every starred one.
    shown.sort_by_key(|m| match star(m) {
        Some(k) => (0, usize::MAX - k),
        None => (1, 0),
    });
    shown
}

/// The model after `current` among `models` (the picker's order of one connector), or before it
/// (`back`), round from one end to the other; `same` says whether two ids name the same model
/// (an alias and its model, `Offering::same`). One not among them goes to the first (the last,
/// `back`). None: no other model.
pub fn neighbor<'a>(
    models: &[&'a str],
    current: &str,
    back: bool,
    same: impl Fn(&str, &str) -> bool,
) -> Option<&'a str> {
    let n = models.len();
    let at = models.iter().position(|m| same(m, current));
    let next = match (at, back) {
        (Some(k), false) => (k + 1) % n.max(1),
        (Some(k), true) => (k + n - 1) % n.max(1),
        (None, false) => 0,
        (None, true) => n.checked_sub(1)?,
    };
    models.get(next).copied().filter(|m| !same(m, current))
}

/// The words typed in a picker's filter, as `matches` compares them (without case or accents).
pub fn filter_words(typed: &str) -> Vec<String> {
    typed.split_whitespace().map(crate::search::fold).collect()
}

/// Whether a model offered under `account` is found by every word of `words` (`filter_words`):
/// in its name as shown, its id, or its account's name. Nothing typed finds every model.
pub fn matches(words: &[String], label: &str, model: &str, account: &str) -> bool {
    if words.is_empty() {
        return true;
    }
    // Folded once for all the words: no word holds a space, so none spans two names.
    let names = crate::search::fold(&format!("{label} {model} {account}"));
    words.iter().all(|w| names.contains(w.as_str()))
}

/// Whether a model of a connector is starred.
pub fn is_favorite(cfg: &Config, connector: &str, model: &str) -> bool {
    cfg.favorite_models.contains(&model_key(connector, model))
}

impl Engine {
    /// Stars a model of a connector (first in its list), or no longer.
    pub fn star_model(&self, connector: &str, model: &str, on: bool) {
        let key = model_key(connector, model);
        self.set_config(|c| {
            c.favorite_models.retain(|k| *k != key);
            if on {
                c.favorite_models.push(key);
            }
        });
    }

    /// Hides a model of a connector from the picker, or shows it again.
    pub fn hide_model(&self, connector: &str, model: &str, on: bool) {
        let key = model_key(connector, model);
        self.set_config(|c| {
            c.hidden_models.retain(|k| *k != key);
            if on {
                c.hidden_models.push(key);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Starred first, the latest starred on top; hidden left out; the rest in order.
    #[test]
    fn the_starred_come_first_and_the_hidden_go() {
        let models = ["a", "b", "c", "d"];
        let mut cfg = Config::default();
        assert_eq!(ordered("x", &models, &cfg), models);
        cfg.favorite_models = vec![model_key("x", "c"), model_key("x", "d")];
        cfg.hidden_models = vec![model_key("x", "b")];
        assert_eq!(ordered("x", &models, &cfg), ["d", "c", "a"]);
        // Another connector's stars and hidden models do not touch this one's.
        assert_eq!(ordered("y", &models, &cfg), models);
        assert!(is_favorite(&cfg, "x", "c"));
        assert!(!is_favorite(&cfg, "y", "c"));
        assert_eq!(
            split_key("x/claude-opus-5-5"),
            Some(("x", "claude-opus-5-5"))
        );
    }

    /// The next model and the one before, round from one end to the other; an alias counts as
    /// its model; a single model has no other.
    #[test]
    fn the_next_model_and_the_one_before() {
        let models = ["a", "b", "c"];
        let eq = |x: &str, y: &str| x == y;
        assert_eq!(neighbor(&models, "a", false, eq), Some("b"));
        assert_eq!(neighbor(&models, "c", false, eq), Some("a"));
        assert_eq!(neighbor(&models, "a", true, eq), Some("c"));
        assert_eq!(neighbor(&models, "zz", false, eq), Some("a"));
        assert_eq!(neighbor(&models, "zz", true, eq), Some("c"));
        let alias = |x: &str, y: &str| x == y || (x == "b" && y == "alias");
        assert_eq!(neighbor(&models, "alias", false, alias), Some("c"));
        assert_eq!(neighbor(&["a"], "a", false, eq), None);
        assert_eq!(neighbor(&[], "a", true, eq), None);
    }

    /// Every word typed is found in the name shown, the id or the account, whatever its case
    /// or accents.
    #[test]
    fn a_model_is_found_by_every_word_typed() {
        let found = |typed: &str| {
            matches(
                &filter_words(typed),
                "Qwen3 30B",
                "qwen/qwen3-30b-a3b",
                "Serveur à moi",
            )
        };
        assert!(found(""));
        assert!(found("QWEN"));
        assert!(found("a3b serveur"));
        assert!(found("serveur a moi"));
        assert!(!found("qwen llama"));
    }
}
