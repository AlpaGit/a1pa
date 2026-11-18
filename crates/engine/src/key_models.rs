//! An API key's models, as its provider lists them (docs/CONNECTORS.md §1.1): read at rest once
//! the app asks (`Engine::read_models`, after its window is shown, as the accounts' windows),
//! when a key is added or changed, then again every `EVERY_MS` (`BATTERY_MS` on battery), two
//! reads at a time with the accounts'; nothing generated, nothing billed. What a read finds is the
//! key's offer (the usage book, as an account's), which every interface draws its picker from
//! (`connect::Offering`), and is kept across restarts (`lists`). A read that fails keeps the last
//! list; a key never read shows the catalog written in a1pa. The connector of the key answers a
//! model the catalog does not know by what the list said of it (`alpaa_connectors`).

mod lists;
mod offer;

use std::sync::Arc;
use std::time::Duration;

use alpaa_connectors::{AnthropicApi, ApiConfig, ListFailure, ListedModel, Offer, OpenAiApi};
use alpaa_core::BoxFuture;

use crate::config::{ConnectorConfig, ConnectorKind};
use crate::limits::now_ms;
use crate::{Engine, Inner};

pub(crate) use lists::Lists;
pub(crate) use offer::offered;

/// Reads an API key's model list; None: not an API key, or one with no key.
pub type ModelReader = Arc<
    dyn Fn(&ConnectorConfig) -> BoxFuture<'static, Option<Result<Arc<[ListedModel]>, ListFailure>>>
        + Send
        + Sync,
>;

/// How often the keys are looked at, for those due a read.
const LOOK: Duration = Duration::from_secs(60);
/// A key's list is read again this long after a read that worked (ms), as an idle account's
/// windows are: a list changes when its provider releases or retires a model.
const EVERY_MS: i64 = 600_000;
/// On battery: a request made for little wakes the machine.
const BATTERY_MS: i64 = 900_000;

/// Whether key `c`, as a read was asked with it, is still the one the settings `cfg` hold (read
/// under the settings' lock: a key changed or removed meanwhile is forgotten after it).
fn same_key(cfg: &crate::config::Config, c: &ConnectorConfig) -> bool {
    cfg.connector(&c.id)
        .is_some_and(|now| (now.kind, &now.key, &now.base_url) == (c.kind, &c.key, &c.base_url))
}

/// Whether `kind` is an API key's, whose provider lists its models for it.
fn is_key(kind: ConnectorKind) -> bool {
    matches!(kind, ConnectorKind::AnthropicApi | ConnectorKind::OpenaiApi)
}

/// What key `c`'s connector sends with: its key and its address. None: no key.
fn api_of(c: &ConnectorConfig) -> Option<ApiConfig> {
    let key = c.key.as_deref().filter(|k| !k.trim().is_empty())?;
    // Owned: the settings of a request that outlives the connector's (a key and an address).
    Some(match &c.base_url {
        Some(url) => ApiConfig::new(key).with_base_url(url.as_str()),
        None => ApiConfig::new(key),
    })
}

/// Each provider's own list, read with the key (what the app gives `Engine::read_models`).
pub fn reader() -> ModelReader {
    // Shared: the engine and each read it starts hold the reader.
    Arc::new(
        |c: &ConnectorConfig| -> BoxFuture<'static, Option<Result<Arc<[ListedModel]>, ListFailure>>> {
            let Some(api) = api_of(c) else {
                return Box::pin(async { None });
            };
            match c.kind {
                ConnectorKind::AnthropicApi => {
                    Box::pin(async move { Some(AnthropicApi::read_models(&api).await) })
                }
                ConnectorKind::OpenaiApi => {
                    Box::pin(async move { Some(OpenAiApi::read_models(&api).await) })
                }
                _ => Box::pin(async { None }),
            }
        },
    )
}

impl Engine {
    /// From now on, reads each API key's model list at rest with `reader` (the app passes
    /// `key_models::reader()` once its window is shown): every key at once, then each again
    /// `EVERY_MS` after its last read that worked. Asked again, it changes nothing. Never blocks.
    pub fn read_models(&self, reader: ModelReader) {
        if self.inner.models.set(reader).is_err() {
            return;
        }
        let weak = Arc::downgrade(&self.inner);
        self.inner.rt.spawn(async move {
            let mut tick = tokio::time::interval(LOOK);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                let Some(inner) = weak.upgrade() else {
                    break;
                };
                let every = match crate::power::on_battery() {
                    true => BATTERY_MS,
                    false => EVERY_MS,
                };
                for c in inner.keys() {
                    // Shared with the read, which outlives this pass.
                    let reading = Arc::clone(&inner);
                    inner
                        .rt
                        .spawn(async move { reading.read_models_of(c, Read::Pace(every)).await });
                }
            }
        });
    }

    /// A gesture of the user's touched connector `id`'s models (its row opened in the settings,
    /// the picker opened on it, one of its models chosen): a key its provider refused to list
    /// them to is read at once, even during its wait, once a minute at most that way
    /// (`Cadence::touch`); without a gesture, its wait stays. An account whose catalogue has
    /// not arrived reads it without waiting for the next usage pass. Never blocks.
    pub fn models_touched(&self, id: &str) {
        self.inner.account_models_touched(id);
        self.inner.key_touched(id);
    }
}

/// When a read of a key's list runs.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Read {
    /// Unless one worked within this (ms), or failed ones call for a longer wait: the reads at
    /// rest.
    Pace(i64),
    /// Now: the key added or changed.
    Now,
    /// Now, a gesture of the user's asked it (`Engine::models_touched`).
    Touched,
}

impl Inner {
    /// See `Engine::models_touched`.
    pub(crate) fn key_touched(self: &Arc<Self>, id: &str) {
        if self.models.get().is_none() || self.pretend.get().is_some() {
            return;
        }
        // Copied: the read started below keeps the key's settings.
        let Some(c) = self
            .config
            .read()
            .connector(id)
            .filter(|c| is_key(c.kind))
            .cloned()
        else {
            return;
        };
        if !self.cadence.touch(id, now_ms()) {
            return;
        }
        // Shared with the read, which outlives this call.
        let inner = Arc::clone(self);
        self.rt
            .spawn(async move { inner.read_models_of(c, Read::Touched).await });
    }

    /// The API keys of the settings. Copied: each read keeps its key's settings.
    fn keys(&self) -> Vec<ConnectorConfig> {
        self.config
            .read()
            .connectors
            .iter()
            .filter(|c| is_key(c.kind))
            .cloned()
            .collect()
    }

    /// At the start, before any turn resumes: each key's last list, as an earlier run read it,
    /// to its offer and to its connectors; the lists of connectors gone are forgotten.
    pub(crate) fn restore_key_models(&self) {
        let cfg = self.config.read();
        let is_kept_key = |id: &str| cfg.connector(id).is_some_and(|c| is_key(c.kind));
        self.key_lists.keep_only(is_kept_key);
        for c in cfg.connectors.iter().filter(|c| is_key(c.kind)) {
            let (Some(list), Some(api)) = (self.key_lists.get(&c.id), api_of(c)) else {
                continue;
            };
            let models = offered(crate::connect::catalog(c.kind), &list);
            match c.kind {
                ConnectorKind::AnthropicApi => AnthropicApi::keep_models(&api, list),
                _ => OpenAiApi::keep_models(&api, list),
            }
            self.usage.lock().offer(
                &c.id,
                Offer {
                    identity: None,
                    models,
                    commands: Vec::new(),
                },
            );
        }
    }

    /// Key `id` added, or its key or address changed: what was read for it before goes (it
    /// said nothing of this key), and its list is read now, once a reader was given.
    pub(crate) fn key_changed(self: &Arc<Self>, id: &str) {
        // Copied: the read started below keeps the key's settings.
        let Some(c) = self.config.read().connector(id).cloned() else {
            return;
        };
        if !is_key(c.kind) {
            return;
        }
        self.key_lists.set(id, None);
        self.usage.lock().forget_account(id);
        // Another key: what the old one's reads were (refused, failing) says nothing of it.
        self.cadence.forget(id);
        // No reader yet (the window not shown, a test): the first pass reads it.
        if self.models.get().is_none() {
            return;
        }
        // Shared with the read, which outlives this call.
        let inner = Arc::clone(self);
        self.rt
            .spawn(async move { inner.read_models_of(c, Read::Now).await });
    }

    /// Reads key `c`'s model list as `when` says, unless no reader was given (tests, demos:
    /// nothing is ever asked of a provider).
    pub(crate) async fn read_models_of(self: &Arc<Self>, c: ConnectorConfig, when: Read) {
        // A scenario's keys read nothing: their lists are the ones it seeded.
        if self.pretend.get().is_some() {
            return;
        }
        // Shared: the read runs on its own share of the reader.
        let Some(reader) = self.models.get().map(Arc::clone) else {
            return;
        };
        let due = || match when {
            Read::Pace(every) => self.cadence.may_read(&c.id, now_ms(), every),
            Read::Now | Read::Touched => true,
        };
        if !due() {
            return;
        }
        // Two reads at a time, the accounts' included; another pass may have read it meanwhile.
        let _turn = self.cadence.reading.acquire().await.ok();
        if !due() {
            return;
        }
        let Some(read) = reader(&c).await else {
            return;
        };
        let at = now_ms();
        let listed = match read {
            Ok(listed) => listed,
            // The last list stays on show (none yet: the catalog's), and the next read waits
            // longer each time (`cadence`), far longer when the provider refused: a key without
            // the right to list its models still answers calls, and is not said disconnected.
            // A read a gesture asked of a refused key changes no wait (`Cadence::touch`); one
            // for a key since changed says nothing of the new key.
            Err(failed) => {
                tracing::debug!("connector {}: its model list: {failed}", c.id);
                let cfg = self.config.read();
                if !same_key(&cfg, &c) {
                    return;
                }
                match (failed.refused, when) {
                    (_, Read::Touched) if self.cadence.kept(&c.id).refused => {}
                    (true, _) => self.cadence.refused(&c.id, at),
                    (false, _) => self.cadence.tried(&c.id, at, None),
                }
                return;
            }
        };
        let models = offered(crate::connect::catalog(c.kind), &listed);
        {
            // Under the settings' lock: a key changed or removed meanwhile is forgotten after
            // this, or before this sees it; its old list never stays for the new key.
            let cfg = self.config.read();
            if !same_key(&cfg, &c) {
                return;
            }
            self.cadence
                .tried(&c.id, at, Some((at.saturating_add(EVERY_MS), EVERY_MS)));
            self.key_lists.set(&c.id, Some(listed));
            let mut usage = self.usage.lock();
            if usage.offered(&c.id).is_some_and(|o| o.models == models) {
                return;
            }
            usage.offer(
                &c.id,
                Offer {
                    identity: None,
                    models,
                    commands: Vec::new(),
                },
            );
        }
        // The settings' default pick on this key, on a model it no longer lists: moved once to
        // the one that stands for it, so every interface shows what a new conversation runs on.
        let moved = {
            let cfg = self.config.read();
            cfg.default_pick
                .clone()
                .filter(|p| p.connector == c.id)
                .map(|p| self.offered_pick(&cfg, p))
                .filter(|p| cfg.default_pick.as_ref() != Some(p))
        };
        match moved {
            // Told to the interfaces with the connectors.
            Some(p) => self.set_config(|cfg| cfg.default_pick = Some(p)),
            None => self.emit_connectors(),
        }
    }
}

#[cfg(test)]
mod tests;
