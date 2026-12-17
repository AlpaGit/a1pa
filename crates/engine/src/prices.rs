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
    /// What `usage` costs at normal speed, in micro-USD, rounded up.
    pub fn cost(&self, usage: &Usage) -> u64 {
        self.cost_at(None, usage)
    }

    /// What `usage` costs at `speed`, in micro-USD, rounded up (as the built-in table counts),
    /// its web searches at the provider's own price (`alpaa_connectors::searches_cost`): the
    /// user's price is for the model's tokens.
    pub fn cost_at(&self, speed: Option<&str>, usage: &Usage) -> u64 {
        self.unit_rate()
            .with_speed(speed)
            .cost(
                usage.input,
                usage.cache_read,
                usage.cache_write,
                usage.output,
            )
            .saturating_add(alpaa_connectors::searches_cost(usage))
    }

    /// Nano-USD per token for each kind of token (cache reads and writes default to input).
    pub fn unit_rate(&self) -> alpaa_connectors::UnitRate {
        alpaa_connectors::UnitRate::from_usd(
            self.input,
            self.cache_write.unwrap_or(self.input),
            self.cache_read.unwrap_or(self.input),
            self.output,
        )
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
            Some(price) => price.cost_at(pick.speed.as_deref(), usage),
            None => base(pick, usage),
        }
    });
    (pricer, engine)
}

/// A read-only snapshot of prices, connector kinds and CLI alias resolutions taken once per
/// Analytics read, off the engine's locks. Values both API-key calls (for cache savings) and
/// account calls (theoretical API-equivalent cost at public list rates or user `[prices]`, for
/// the day of the call and its speed).
pub(crate) struct PriceBook {
    prices: std::collections::BTreeMap<String, ModelPrice>,
    anthropic_accounts: Vec<String>,
    paid_connectors: Vec<String>,
    /// `(connector_id, offered_id, resolved_model)` for CLI aliases whose resolved id differs.
    resolved: Vec<(String, String, String)>,
}

/// A model resolved once for `(connector, model)`: either a user `[prices]` override or a
/// canonical built-in table id. `Copy` so `Tally::analytics` caches it once per model across the
/// whole year without re-running `PriceBook::resolve`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ResolvedPrice {
    User(ModelPrice),
    Table(&'static str),
}

impl PriceBook {
    /// Snapshots user `[prices]`, connector kinds and live CLI alias resolutions once, so the
    /// Analytics read never touches the config or usage locks per row.
    pub(crate) fn snapshot(inner: &Inner) -> PriceBook {
        let (prices, anthropic_accounts, paid_connectors) = {
            let cfg = inner.config.read();
            // Cloned once per Analytics read so the lock is dropped before reading tally files.
            let prices = cfg.prices.clone();
            let accounts = cfg
                .connectors
                .iter()
                .filter(|c| c.kind == crate::config::ConnectorKind::AnthropicAccount)
                .map(|c| c.id.clone())
                .collect();
            let paid = cfg
                .connectors
                .iter()
                .filter(|c| c.kind.costs_money())
                .map(|c| c.id.clone())
                .collect();
            (prices, accounts, paid)
        };
        let resolved = inner.usage.lock().offered_aliases();
        PriceBook {
            prices,
            anthropic_accounts,
            paid_connectors,
            resolved,
        }
    }

    fn is_anthropic_account(&self, connector: &str) -> bool {
        self.anthropic_accounts.iter().any(|id| id == connector)
    }

    /// Whether `connector` is a billed connector (API key or server) rather than a subscription
    /// account: a historical unbilled row valued retroactively on one counts as paid, not as an
    /// account's theoretical API equivalent.
    pub(crate) fn is_paid_connector(&self, connector: &str) -> bool {
        self.paid_connectors.iter().any(|id| id == connector)
    }

    fn offered_model<'a>(&'a self, connector: &str, model: &'a str) -> Option<&'a str> {
        self.resolved
            .iter()
            .find(|(c, id, _)| c == connector && id == model)
            .map(|(_, _, resolved)| resolved.as_str())
    }

    /// Resolves `(connector, model)` to either a user `[prices]` entry or a canonical built-in
    /// table model id (None: unpriced local or unknown model).
    pub(crate) fn resolve(&self, connector: &str, model: &str) -> Option<ResolvedPrice> {
        if let Some(p) = self.prices.get(model) {
            return Some(ResolvedPrice::User(*p));
        }
        let anthropic = self.is_anthropic_account(connector);
        if let Some(offered) = self.offered_model(connector, model) {
            if let Some(p) = self.prices.get(offered) {
                return Some(ResolvedPrice::User(*p));
            }
            if let Some(canon) = alpaa_connectors::resolve_model(offered, anthropic) {
                return Some(match self.prices.get(canon) {
                    Some(p) => ResolvedPrice::User(*p),
                    None => ResolvedPrice::Table(canon),
                });
            }
        }
        let canon = alpaa_connectors::resolve_model(model, anthropic)?;
        Some(match self.prices.get(canon) {
            Some(p) => ResolvedPrice::User(*p),
            None => ResolvedPrice::Table(canon),
        })
    }

    /// The effective price-change day for a resolved model on tally `day`: `Day(0)` for undated
    /// models or user `[prices]`, else the latest dated change by `day`.
    pub(crate) fn price_day(
        resolved: ResolvedPrice,
        day: crate::tally::DayNo,
    ) -> alpaa_connectors::Day {
        match resolved {
            ResolvedPrice::Table(canon) => {
                alpaa_connectors::price_day(canon, alpaa_connectors::Day::from_days(day))
            }
            ResolvedPrice::User(_) => alpaa_connectors::Day::from_days(0),
        }
    }

    /// The unit rate for a resolved model at `speed` on effective `price_day`, or `None` when
    /// no price is known.
    pub(crate) fn unit_rate(
        resolved: ResolvedPrice,
        speed: Option<&str>,
        price_day: alpaa_connectors::Day,
    ) -> Option<alpaa_connectors::UnitRate> {
        match resolved {
            ResolvedPrice::User(p) => Some(p.unit_rate().with_speed(speed)),
            ResolvedPrice::Table(canon) => alpaa_connectors::rate(canon, price_day)
                .map(|r| alpaa_connectors::UnitRate::from_model_rate(canon, r, speed, price_day)),
        }
    }
}

impl crate::tally::PriceSource for PriceBook {
    type Resolved = ResolvedPrice;

    fn resolve(&self, connector: &str, model: &str) -> Option<Self::Resolved> {
        PriceBook::resolve(self, connector, model)
    }

    fn price_day(
        &self,
        resolved: Self::Resolved,
        day: crate::tally::DayNo,
    ) -> alpaa_connectors::Day {
        PriceBook::price_day(resolved, day)
    }

    fn unit_rate(
        &self,
        resolved: Self::Resolved,
        speed: Option<&str>,
        price_day: alpaa_connectors::Day,
    ) -> Option<alpaa_connectors::UnitRate> {
        PriceBook::unit_rate(resolved, speed, price_day)
    }

    fn is_paid_connector(&self, connector: &str) -> bool {
        PriceBook::is_paid_connector(self, connector)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `PriceBook` resolves account aliases, offered resolutions, user `[prices]` overrides,
    /// dated price changes and speeds, while leaving unknown models and generic ACP `default`
    /// unpriced.
    #[test]
    fn price_book_resolves_accounts_user_overrides_and_dates() {
        let book = PriceBook {
            prices: std::collections::BTreeMap::from([
                (
                    "qwen3-30b-a3b".into(),
                    ModelPrice {
                        input: 0.5,
                        output: 2.0,
                        cache_read: Some(0.1),
                        cache_write: None,
                    },
                ),
                (
                    "claude-sonnet-5-5".into(),
                    ModelPrice {
                        input: 1.5,
                        output: 7.5,
                        cache_read: Some(0.05),
                        cache_write: Some(2.0),
                    },
                ),
            ]),
            anthropic_accounts: vec!["claude-perso".into()],
            paid_connectors: vec!["openai".into(), "ollama".into()],
            resolved: vec![(
                "claude-perso".into(),
                "custom-alias".into(),
                "claude-haiku-5-5".into(),
            )],
        };
        let before = 20_787; // 2026-11-30
        let after = 20_788; // 2026-12-01 (Carbon doubles from $2 to $4)
        let rate_on = |connector: &str, model: &str, speed: Option<&str>, day: i32| {
            let r = book.resolve(connector, model)?;
            let pd = PriceBook::price_day(r, day);
            PriceBook::unit_rate(r, speed, pd)
        };
        // Paid vs account connectors.
        assert!(book.is_paid_connector("openai"));
        assert!(book.is_paid_connector("ollama"));
        assert!(!book.is_paid_connector("claude-perso"));
        // Claude Code `[1m]` alias maps to Opus 5.5 and scales with fast speed.
        let opus = rate_on("claude-perso", "opus[1m]", None, before).unwrap();
        let opus_fast =
            rate_on("claude-perso", "opus[1m]", Some(alpaa_core::FAST), before).unwrap();
        assert_eq!(opus.cost(1_000_000, 0, 0, 0), 4_000_000);
        assert_eq!(opus_fast.cost(1_000_000, 0, 0, 0), 8_000_000);
        // `default` resolves on an Anthropic account, never on a generic agent.
        assert_eq!(rate_on("claude-perso", "default", None, before), Some(opus));
        assert_eq!(rate_on("generic-agent", "default", None, before), None);
        // Offered resolution maps a CLI alias to its concrete model.
        let haiku = rate_on("claude-perso", "custom-alias", None, before).unwrap();
        assert_eq!(haiku.cost(1_000_000, 0, 0, 0), 100_000);
        // User `[prices."claude-sonnet-5-5"]` overrides the built-in rate even for `sonnet[1m]`,
        // and still honours speed multipliers (`fast`: 2x, `ultrafast`: 6x).
        let sonnet = rate_on("claude-perso", "sonnet[1m]", None, before).unwrap();
        let sonnet_fast =
            rate_on("claude-perso", "sonnet[1m]", Some(alpaa_core::FAST), before).unwrap();
        assert_eq!(sonnet.cost(1_000_000, 0, 0, 0), 1_500_000);
        assert_eq!(sonnet_fast.cost(1_000_000, 0, 0, 0), 3_000_000);
        // User `[prices]` also prices a local model, while another local model stays unpriced.
        let qwen = rate_on("ollama", "qwen3-30b-a3b", None, before).unwrap();
        assert_eq!(qwen.cost(1_000_000, 0, 0, 1_000_000), 2_500_000);
        assert_eq!(rate_on("ollama", "llama3:8b", None, before), None);
        // Dated price boundary: Carbon is $2/M on Nov 30 and $4/M on Dec 1.
        let carbon = book.resolve("google", "gemini-4-carbon").unwrap();
        let d_before = PriceBook::price_day(carbon, before);
        let d_after = PriceBook::price_day(carbon, after);
        assert_ne!(d_before, d_after);
        assert_eq!(
            PriceBook::unit_rate(carbon, None, d_before)
                .unwrap()
                .cost(1_000_000, 0, 0, 0),
            2_000_000
        );
        assert_eq!(
            PriceBook::unit_rate(carbon, None, d_after)
                .unwrap()
                .cost(1_000_000, 0, 0, 0),
            4_000_000
        );
        // Historical ChatGPT rows can name a dated snapshot.
        let astra = rate_on("chatgpt", "gpt-6.3-astra-2026-12-12", None, after).unwrap();
        assert_eq!(astra.cost(1_000, 10_000, 2_000, 500), 52_000);
        // Fable alias and GPT-6.2 Sol Ultrafast promo (3x through 2027-02-28, 6x from 2027-03-01).
        let fable = rate_on("claude-perso", "fable", None, before).unwrap();
        assert_eq!(fable.cost(1_000_000, 1_000_000, 0, 0), 8_200_000);
        let sol = book.resolve("chatgpt", "gpt-6.2-sol").unwrap();
        let promo_day = PriceBook::price_day(sol, 20_877); // 2027-02-28
        let list_day = PriceBook::price_day(sol, 20_878); // 2027-03-01
        assert_ne!(promo_day, list_day);
        assert_eq!(
            PriceBook::unit_rate(sol, Some(alpaa_core::ULTRAFAST), promo_day)
                .unwrap()
                .cost(1_000_000, 0, 0, 0),
            6_000_000
        );
        assert_eq!(
            PriceBook::unit_rate(sol, Some(alpaa_core::ULTRAFAST), list_day)
                .unwrap()
                .cost(1_000_000, 0, 0, 0),
            12_000_000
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
        let fast = Pick {
            speed: Some(alpaa_core::FAST.into()),
            ..pick("m")
        };
        assert_eq!(pricer(&fast, &million), 4_000_000, "the user's at fast");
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
