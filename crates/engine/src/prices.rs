//! Prices the user sets per model (`[prices."model"]` in the settings), in USD per million tokens:
//! they take the place of the built-in table for that model, for an endpoint of their own, a
//! negotiated rate, or a model the table does not know yet.

use std::sync::{Arc, OnceLock, Weak};

use alpaa_core::{Pick, Usage};
use serde::{Deserialize, Serialize};

use crate::{Inner, Pricer};

/// A model's price, USD per million tokens. Cache reads and writes cost as input unless said.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelPrice {
    pub input: f64,
    pub output: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<f64>,
}

impl ModelPrice {
    /// What `usage` costs, in micro-USD, rounded up (as the built-in table counts), its web
    /// searches at the provider's own price (`alpaa_connectors::searches_cost`): the user's price
    /// is for the model's tokens.
    pub fn cost(&self, usage: &Usage) -> u64 {
        // Nano-USD per token (USD per million × 1000): the sum is exact integer math.
        let nano = |usd: f64| (usd.max(0.0) * 1000.0).round() as u128;
        let total = u128::from(usage.input) * nano(self.input)
            + u128::from(usage.cache_write) * nano(self.cache_write.unwrap_or(self.input))
            + u128::from(usage.cache_read) * nano(self.cache_read.unwrap_or(self.input))
            + u128::from(usage.output) * nano(self.output);
        u64::try_from(total.div_ceil(1000))
            .unwrap_or(u64::MAX)
            .saturating_add(alpaa_connectors::searches_cost(usage))
    }
}

/// The prices of the settings, by model. A model id written without quotes (`[prices.gpt-5.1]`)
/// reads in TOML as tables inside tables: they are joined back into the id, so the file still
/// reads and no price is lost.
pub(crate) fn read<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<std::collections::BTreeMap<String, ModelPrice>, D::Error> {
    let table = toml::Table::deserialize(d)?;
    let mut out = std::collections::BTreeMap::new();
    gather(&table, "", &mut out);
    Ok(out)
}

pub(crate) fn gather(
    table: &toml::Table,
    prefix: &str,
    out: &mut std::collections::BTreeMap<String, ModelPrice>,
) {
    for (key, value) in table {
        // Owned: the key of the map it is put in, the model's whole name.
        let id = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        let Some(t) = value.as_table() else { continue };
        // A copy for the reading, which takes its value; read once per config.
        match value.clone().try_into::<ModelPrice>() {
            Ok(price) if t.contains_key("input") => {
                out.insert(id, price);
            }
            _ => gather(t, &id, out),
        }
    }
}

/// The pricer the engine counts with: nothing for an account (a plan, not a bill, whatever model
/// id its CLI names), else the user's price for a model when the settings have one, else `base`
/// (the built-in table). It reads the settings as they are at each call; `engine` is filled once
/// the engine exists.
pub(crate) fn with_user_prices(base: Pricer) -> (Pricer, Arc<OnceLock<Weak<Inner>>>) {
    let engine: Arc<OnceLock<Weak<Inner>>> = Arc::new(OnceLock::new());
    // Shared: the pricer reads the engine once it exists; the caller fills it.
    let held = Arc::clone(&engine);
    let pricer: Pricer = Arc::new(move |pick: &Pick, usage: &Usage| {
        let Some(inner) = held.get().and_then(Weak::upgrade) else {
            return base(pick, usage);
        };
        let cfg = inner.config.read();
        if cfg
            .connector(&pick.connector)
            .is_some_and(|c| c.kind.is_account())
        {
            return 0;
        }
        match cfg.prices.get(&pick.model) {
            Some(price) => price.cost(usage),
            None => base(pick, usage),
        }
    });
    (pricer, engine)
}

/// How many tokens `saved_by_cache` prices a rate on: far under any long-prompt tier, and a
/// thousand tokens cost a whole number of micro-USD (both pricers count in whole nano-USD per
/// token), so the rate read back is exact.
const PROBE: u64 = 1_000;

/// What the cache saved on `model` of `connector` at `speed` (None: normal), in micro-USD, given
/// the tokens read from it and written to it: the reads at the price of fresh input less their
/// price read, less what the writes cost over fresh input; never below nothing. At the prices
/// `pricer` holds now (0: none known, or an account's plan). The rates are priced on `PROBE`
/// tokens and scaled: a period's tokens summed would otherwise price as one huge prompt. A call
/// over a long-prompt tier is counted at the normal rates, which errs low.
pub(crate) fn saved_by_cache(
    pricer: &Pricer,
    connector: &str,
    model: &str,
    speed: Option<&str>,
    read: u64,
    written: u64,
) -> u64 {
    if read == 0 {
        return 0;
    }
    // Owned: the pricer takes a pick; once per model of the period asked.
    let pick = Pick {
        connector: connector.to_string(),
        model: model.to_string(),
        effort: None,
        speed: speed.map(str::to_string),
    };
    // Nano-USD a token, as each kind costs.
    let rate = |usage: Usage| i128::from(pricer(&pick, &usage));
    let fresh = rate(Usage {
        input: PROBE,
        ..Usage::default()
    });
    let from_cache = rate(Usage {
        cache_read: PROBE,
        ..Usage::default()
    });
    let to_cache = rate(Usage {
        cache_write: PROBE,
        ..Usage::default()
    });
    let nano = i128::from(read) * (fresh - from_cache) - i128::from(written) * (to_cache - fresh);
    u64::try_from(nano.max(0) / 1_000).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cache saves the reads at the input's price less the read's, less what the writes
    /// cost over fresh input, at the speed served, on any number of tokens (a year of them
    /// prices as rates, not as one long prompt); nothing on a model without a price.
    #[test]
    fn the_cache_saves_its_reads_less_its_writes() {
        let table = crate::connect::pricer();
        let r = alpaa_connectors::rate("claude-opus-5-5").unwrap();
        // USD per million is micro-USD per token.
        let per = |usd: f64| (usd * 1_000_000.0).round() as u64;
        let reads = per(r.input) - per(r.read);
        let writes = per(r.write) - per(r.input);
        assert_eq!(
            saved_by_cache(&table, "k", "claude-opus-5-5", None, 1_000_000, 0),
            reads
        );
        assert_eq!(
            saved_by_cache(&table, "k", "claude-opus-5-5", None, 1_000_000, 100_000),
            reads - writes / 10
        );
        assert_eq!(
            saved_by_cache(
                &table,
                "k",
                "claude-opus-5-5",
                Some(alpaa_core::FAST),
                1_000_000,
                0
            ),
            2 * reads,
            "twice the price, twice the saving"
        );
        // Writes that the reads never paid back save nothing, never less.
        assert_eq!(
            saved_by_cache(&table, "k", "claude-opus-5-5", None, 1, 1_000_000),
            0
        );
        // Haiku's long-prompt rates do not apply: a period is not a prompt.
        let h = alpaa_connectors::rate("claude-haiku-5-5").unwrap();
        assert_eq!(
            saved_by_cache(&table, "k", "claude-haiku-5-5", None, 3_000_000, 0),
            3 * (per(h.input) - per(h.read))
        );
        assert_eq!(
            saved_by_cache(&table, "k", "a-model-of-nobody", None, 1_000_000, 0),
            0
        );
    }

    #[test]
    fn a_price_of_ones_own_counts_every_kind_of_token() {
        let p = ModelPrice {
            input: 3.0,
            output: 15.0,
            cache_read: Some(0.3),
            cache_write: None,
        };
        let u = Usage {
            input: 1000,
            cache_read: 10_000,
            cache_write: 2000,
            output: 500,
            web_searches: 0,
            cache_write_long: 0,
        };
        // 1000×3 + 2000×3 (as input) + 10000×0.3 + 500×15 = 19 500 µUSD.
        assert_eq!(p.cost(&u), 19_500);
        // Two web searches at the provider's cent each: the user's price is the tokens'.
        let searched = Usage {
            web_searches: 2,
            ..u
        };
        assert_eq!(p.cost(&searched), 39_500);
        assert_eq!(p.cost(&Usage::default()), 0);
        // A fraction of a micro-USD is a whole one, as the table counts: one token at
        // 0.25 USD per million is a quarter of one.
        let one = Usage {
            input: 1,
            ..Usage::default()
        };
        let cheap = ModelPrice { input: 0.25, ..p };
        assert_eq!(cheap.cost(&one), 1);
        assert_eq!(p.cost(&one), 3);
    }

    /// The engine prices a call with the user's own price for its model, read at each call
    /// (one set while it runs counts at once), and with the table for the others.
    #[test]
    fn the_engine_prices_with_the_users_own() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (engine, _rx) = crate::Engine::start_on(
            rt.handle().clone(),
            crate::Options {
                paths: crate::config::Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 7),
                features: Default::default(),
            },
        );
        let pick = |model: &str| Pick {
            connector: "c".into(),
            model: model.into(),
            effort: None,
            speed: None,
        };
        let million = Usage {
            input: 1_000_000,
            ..Usage::default()
        };
        let pricer = engine.inner.pricer.clone();
        assert_eq!(pricer(&pick("m"), &million), 7, "the table's");
        engine.set_config(|c| {
            c.prices.insert(
                "m".into(),
                ModelPrice {
                    input: 2.0,
                    output: 0.0,
                    cache_read: None,
                    cache_write: None,
                },
            );
        });
        assert_eq!(pricer(&pick("m"), &million), 2_000_000, "the user's");
        assert_eq!(
            pricer(&pick("other"), &million),
            7,
            "the table's for the others"
        );
        // An account is a plan: what it runs costs nothing here, whatever model it names.
        let mut account = crate::demo::connector();
        account.id = "c".into();
        account.kind = crate::config::ConnectorKind::AnthropicAccount;
        engine.add_connector(account);
        assert_eq!(pricer(&pick("m"), &million), 0, "an account's");
        engine.shutdown();
    }

    /// `[prices.gpt-5.1]`, unquoted, is still the price of `gpt-5.1`.
    #[test]
    fn an_unquoted_model_id_keeps_its_price() {
        #[derive(Deserialize)]
        struct File {
            #[serde(deserialize_with = "read")]
            prices: std::collections::BTreeMap<String, ModelPrice>,
        }
        let f: File = toml::from_str(
            "[prices.gpt-5.1]
input = 1.0
output = 8.0

[prices.\"claude-x\"]
input = 2.0
output = 4.0
",
        )
        .unwrap();
        assert_eq!(f.prices["gpt-5.1"].output, 8.0);
        assert_eq!(f.prices["claude-x"].input, 2.0);
        assert_eq!(f.prices.len(), 2);
    }
}
