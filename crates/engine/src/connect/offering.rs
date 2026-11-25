//! What a connector offers, as the interfaces and the engine read it: its kind's catalog, a
//! server's or an agent's own list, and for an account whose CLI told it, or an API key whose
//! provider listed them (`key_models`), every model it can use (docs/CONNECTORS.md §1.1, §3,
//! §7), each with its efforts and its speeds. The options of a model are data: an interface
//! draws them from here, never from the provider's name.

use alpaa_connectors::{Model, Offer, OfferedModel};
use alpaa_core::Pick;

use super::{catalog, documented, model_label, range, server_models};
use crate::ConnectorView;
use crate::config::{ConnectorConfig, ConnectorKind};

/// Words that name a model for completions only, which a chat never runs on (`davinci-002`,
/// `gpt-3.5-turbo-instruct`): an OpenAI key's list says nothing of what a model does, only its
/// name does. Shown in the picker all the same (the user may want one), never taken for him.
const COMPLETION_ONLY: [&str; 5] = ["instruct", "davinci", "babbage", "curie", "ada"];

/// Whether a new conversation, a tier or the switch may take model `id` of a key: not one whose
/// name says it does completions only (`COMPLETION_ONLY`), nor a fine-tune of the user's (`ft:`,
/// often the newest listed). Both stay in the picker.
fn general(id: &str) -> bool {
    !id.starts_with("ft:")
        && !id
            .split(['-', '_', '.', ':', '/'])
            .any(|w| COMPLETION_ONLY.iter().any(|c| c.eq_ignore_ascii_case(w)))
}

/// A connector's settings and what its account told it offers: borrowed from a `ConnectorView`
/// (`of`), or from the engine's usage book.
#[derive(Clone, Copy)]
pub struct Offering<'a> {
    pub config: &'a ConnectorConfig,
    /// The models its CLI listed; empty: none told, or not an account.
    pub offered: &'a [OfferedModel],
}

impl<'a> Offering<'a> {
    pub fn of(view: &'a ConnectorView) -> Offering<'a> {
        Offering {
            config: &view.config,
            offered: &view.offered,
        }
    }

    /// Settings alone: what the kind's catalog or the settings list.
    pub fn settings(config: &'a ConnectorConfig) -> Offering<'a> {
        Offering {
            config,
            offered: &[],
        }
    }

    /// The settings and what the connector's account or its key's provider told it offers (the
    /// engine's usage book: `UsageBook::offered`); None: nothing told yet.
    pub fn with_offer(config: &'a ConnectorConfig, offer: Option<&'a Offer>) -> Offering<'a> {
        Offering {
            config,
            offered: offer.map_or(&[][..], |o| o.models.as_slice()),
        }
    }

    /// Whether `model` is one it offers now (by its id or another that names it here); any while
    /// nothing was told (the catalog and the settings stand until a read says more).
    pub fn offers(&self, model: &str) -> bool {
        self.offered.is_empty()
            || self
                .models()
                .iter()
                .any(|m| *m == model || self.same(m, model))
    }

    /// The model a new conversation takes here: the first (best) it offers. A key whose provider
    /// listed its models (`keyed`): its catalog walked in its order, each model taken where the
    /// key lists it, else the one the key lists of its range (`in_range`: a newer Sol stands where
    /// the catalog has one, the place the catalog gives that range); else its newest general
    /// model (they come newest first), never one for completions only nor a fine-tune; else its
    /// first.
    pub fn default_model(&self) -> Option<&'a str> {
        // Allocated: the ids offered (borrowed), once.
        let listed = self.models();
        if !self.keyed() {
            return listed.first().copied();
        }
        let by_catalog = catalog(self.config.kind).iter().find_map(|c| {
            listed
                .iter()
                .copied()
                .find(|l| *l == c.id)
                .or_else(|| range(c.id).and_then(|r| self.in_range(r)))
        });
        by_catalog
            .or_else(|| listed.iter().copied().find(|l| general(l)))
            .or_else(|| listed.first().copied())
    }

    /// Whether it is an API key whose provider listed its models (`key_models`).
    fn keyed(&self) -> bool {
        !self.offered.is_empty()
            && matches!(
                self.config.kind,
                ConnectorKind::AnthropicApi | ConnectorKind::OpenaiApi
            )
    }

    /// The model of range `want` it offers that stands for the range (`range`): never one for
    /// completions only nor a fine-tune (`general`), the range's own model (`gpt-7-sol`) before a
    /// variant of it (`gpt-7-sol-mini`), in its order (a key's unknown models come newest first).
    pub(crate) fn in_range(&self, want: &str) -> Option<&'a str> {
        // Allocated: the ids offered (borrowed), once per range asked.
        let listed = self.models();
        let of_range = |l: &&str| range(l) == Some(want) && general(l);
        // A variant names more after its range: a word of letters (`mini`), not a version.
        let variant = |l: &str| {
            l.split('-')
                .skip_while(|w| *w != want)
                .skip(1)
                .any(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphabetic()))
        };
        let candidates = || listed.iter().copied().filter(of_range);
        candidates()
            .find(|l| !variant(l))
            .or_else(|| candidates().next())
    }

    /// The most capable model it offers, by the tier its catalog declares: an account's, the
    /// first of its catalog's top tier it offers (neither light nor middle), else of its middle
    /// tier, else its light one (its own first listed is the plan's choice, which may be a
    /// lighter one); else its default.
    pub fn best_model(&self) -> Option<&'a str> {
        if self.config.kind.is_account() {
            // Allocated: the ids offered (borrowed), once.
            let listed = self.models();
            let offered = |m: &Model| {
                self.offered.is_empty() || listed.iter().any(|l| *l == m.id || self.same(l, m.id))
            };
            let catalog = catalog(self.config.kind);
            let tiers: [fn(&Model) -> bool; 3] =
                [|m| !m.light && !m.middle, |m| m.middle, |m| m.light];
            // Each tier's model where it is offered: a catalog's id names the latest of its range
            // an account lists (`told`: a newer Sol stands at Sol's tier, `resolved` names it).
            let best = tiers
                .iter()
                .find_map(|tier| catalog.iter().find(|m| tier(m) && offered(m)).map(|m| m.id));
            if best.is_some() {
                return best;
            }
        }
        self.default_model()
    }

    /// Its light model (cheap and fast, as its catalog declares the tier), among those it offers
    /// now; None if it offers none (a server's models declare no tier, but where its preset's
    /// documentation ranks them).
    pub fn light_model(&self) -> Option<&'a str> {
        let light = self.tier(|m| m.light);
        // A Google plan without Google's light model (Pro lists no Flash-Lite): its middle one,
        // the cheapest it lists.
        match (light, self.config.kind) {
            (None, ConnectorKind::GoogleAccount) => self.middle_model(),
            _ => light,
        }
    }

    /// Its middle model, as the catalog declares the tier, among those it offers now.
    pub fn middle_model(&self) -> Option<&'a str> {
        self.tier(|m| m.middle)
    }

    /// A key's: the first model of the catalog's tier `of` its provider still lists; else the
    /// one it lists of the same range (its unknown models come newest first: a newer Haiku in
    /// place of the catalog's); never one it no longer lists. Nothing read yet, or an account
    /// (its CLI takes the catalog's alias of the tier, `sonnet`, for the latest of the family,
    /// whatever its own list names): the catalog's first of the tier, but a model only some keys
    /// have (`listed_only`) before a list names it.
    fn tier(&self, of: impl Fn(&Model) -> bool) -> Option<&'a str> {
        let tier = || documented(self.config).iter().filter(|m| of(m));
        // A Google account: the tier's documented model its sessions list (`google::tier`).
        if self.config.kind == ConnectorKind::GoogleAccount {
            let listed = self.models();
            return tier().find(|m| listed.contains(&m.id)).map(|m| m.id);
        }
        if self.config.kind.is_account() {
            return tier().next().map(|m| m.id);
        }
        // A server: the tier's model where its settings list it (as its list was read).
        // The settings' own slice, searched in place: one held as a path (`models/…`) stands
        // for the documented id (a tier is never a model its preset retires).
        if let Some(held) = server_models(self.config) {
            return tier().find_map(|m| {
                held.iter()
                    .map(|h| h.id.as_str())
                    .find(|h| crate::servers::bare(h) == m.id)
            });
        }
        if self.offered.is_empty() {
            return tier().find(|m| !m.listed_only).map(|m| m.id);
        }
        // Borrowed: the ids offered, once per tier asked.
        let listed = self.models();
        let offered = |id: &str| listed.iter().any(|l| *l == id || self.same(l, id));
        if let Some(m) = tier().find(|m| offered(m.id)) {
            return Some(m.id);
        }
        tier().find_map(|m| self.in_range(range(m.id)?))
    }

    /// The model `model` stands for here: an alias (`opus`, Claude Code's `default`) as the model
    /// its account told it resolves to, else itself.
    pub fn resolved<'m>(&self, model: &'m str) -> &'m str
    where
        'a: 'm,
    {
        match self.told(model) {
            Some(m) if !m.model.is_empty() => m.model.as_str(),
            _ => model,
        }
    }

    /// The models it offers, best first: every one its account listed (Claude Code's `default`
    /// as the model it stands for, unless another entry names that one), else its catalog or
    /// its settings' list.
    pub fn models(&self) -> Vec<&'a str> {
        if self.offered.is_empty() {
            return super::models(self.config);
        }
        // Owned: borrowed ids, one per model listed (a dozen), the order the picker shows.
        let mut out: Vec<&'a str> = Vec::with_capacity(self.offered.len());
        for m in self.offered {
            let id = if m.id == "default" {
                m.model.as_str()
            } else {
                m.id.as_str()
            };
            let named_elsewhere = m.id == "default"
                && self
                    .offered
                    .iter()
                    .any(|o| o.id != "default" && (o.model == m.model || o.id == m.model));
            if !named_elsewhere && !out.contains(&id) {
                out.push(id);
            }
        }
        super::add_own(self.config, &mut out);
        out
    }

    /// The other ids that name `model` here, beyond those `listed` (its `models()`): its
    /// catalog's alias (`opus`), Claude Code's `default`. A conversation's pick may hold one;
    /// an interface that compares ids finds the model by them.
    pub fn aliases(&self, model: &str, listed: &[&str]) -> Vec<&'a str> {
        let catalog = catalog(self.config.kind).iter().map(|c| c.id);
        let told = self.offered.iter().map(|m| m.id.as_str());
        // Owned: a few short ids, once per model the phone's line lists.
        let mut out: Vec<&'a str> = Vec::new();
        for alias in catalog.chain(told) {
            if alias != model
                && !listed.contains(&alias)
                && !out.contains(&alias)
                && self.same(alias, model)
            {
                out.push(alias);
            }
        }
        out
    }

    /// What the account told of `model`: its own entry, the one that resolves to it, or for an
    /// alias of a family (`opus`) the first of that family it lists. A key's catalog holds whole
    /// ids, no alias: a model its provider no longer lists is told nothing, never taken for a
    /// newer one of its family.
    fn told(&self, model: &str) -> Option<&'a OfferedModel> {
        let all = self.offered;
        all.iter()
            .find(|m| m.id == model)
            .or_else(|| all.iter().find(|m| m.model == model))
            .or_else(|| {
                let alias = self.config.kind.is_account()
                    && catalog(self.config.kind).iter().any(|c| c.id == model);
                let range = super::range(model).filter(|_| alias)?;
                all.iter()
                    .find(|m| super::range(&m.model) == Some(range) && !m.model.ends_with(']'))
            })
    }

    /// Whether two ids name the same model here (an alias and the model it stands for).
    pub fn same(&self, a: &str, b: &str) -> bool {
        if a == b {
            return true;
        }
        // A larger window of a model is another choice of it.
        let window = |id: &str| id.ends_with(']');
        match (self.told(a), self.told(b)) {
            (Some(x), Some(y)) => x.model == y.model && window(&x.id) == window(&y.id),
            _ => false,
        }
    }

    /// The efforts `model` takes, least first; none for a model it does not offer. Owned: a few
    /// borrowed words, the same list whichever source told them.
    pub fn efforts(&self, model: &str) -> Vec<&'a str> {
        match self.told(model) {
            Some(m) => m.efforts.iter().map(String::as_str).collect(),
            None => super::efforts(self.config, model),
        }
    }

    pub fn takes_effort(&self, model: &str, effort: &str) -> bool {
        self.efforts(model).contains(&effort)
    }

    /// The effort `model` runs at when none is chosen, always one of its levels: the one its
    /// account says, else the one its provider documents (`alpaa_connectors::Model`), else the
    /// middle one (`middle_effort`). None only for a model that takes no level. There is no
    /// "default" choice: a conversation shows and sends this level, by its name.
    pub fn default_effort(&self, model: &str) -> Option<&'a str> {
        let levels = self.efforts(model);
        // The account's word, else the documentation's (the catalog, by the id it is chosen by).
        let written = || {
            let id = crate::servers::bare(model);
            documented(self.config)
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| m.default_effort)
        };
        let declared = self
            .told(model)
            .and_then(|m| m.default_effort.as_deref())
            .or_else(written);
        match declared.and_then(|d| levels.iter().find(|l| **l == d)) {
            Some(level) => Some(level),
            None => super::efforts::middle_effort(&levels),
        }
    }

    /// The least effort at which `model` looks into a conversation's memory on its own, as the
    /// catalog says it (`Model::recalls_from`), among the levels it takes; None: no such floor.
    pub fn recalls_from(&self, model: &str) -> Option<&'a str> {
        let id = crate::servers::bare(model);
        let floor = documented(self.config)
            .iter()
            .find(|m| m.id == id)
            .and_then(|m| m.recalls_from)?;
        self.efforts(model).into_iter().find(|l| *l == floor)
    }

    /// The effort `model` runs at with `chosen` (the conversation's pick): that one where the
    /// model takes it, else its default level; None for a model that takes no level.
    pub fn effort_in_force(&self, model: &str, chosen: Option<&str>) -> Option<&'a str> {
        let levels = self.efforts(model);
        match chosen.and_then(|c| levels.iter().find(|l| **l == c)) {
            Some(level) => Some(level),
            None => self.default_effort(model),
        }
    }

    /// Whether `model` takes any effort level (asked on every frame the composer draws).
    pub fn takes_efforts(&self, model: &str) -> bool {
        match self.told(model) {
            Some(m) => !m.efforts.is_empty(),
            None => super::takes_efforts(self.config, model),
        }
    }

    /// The speeds `model` runs at beyond its normal one, slowest first: what its account told,
    /// else its catalog's, else what its settings declare (a server's model set by hand). Owned:
    /// two borrowed words at most, the same list whichever source told them.
    pub fn speeds(&self, model: &str) -> Vec<&'a str> {
        if let Some(m) = self.told(model) {
            return m.speeds.iter().map(|s| s.id.as_str()).collect();
        }
        if let Some(list) = server_models(self.config) {
            return list
                .iter()
                .find(|m| m.id == model)
                .map(|m| m.speeds.iter().map(String::as_str).collect())
                .unwrap_or_default();
        }
        catalog(self.config.kind)
            .iter()
            .find(|m| m.id == model)
            .map(|m| m.speeds.to_vec())
            .unwrap_or_default()
    }

    pub fn takes_speed(&self, model: &str, speed: &str) -> bool {
        self.speeds(model).contains(&speed)
    }

    /// `pick` with only the effort and the speed its model takes here: those it carries from
    /// another model (a pick moved, a preset's on the model of `-m`, the last pick's on a model
    /// picked) go where its model does not take them.
    pub fn taken(&self, pick: Pick) -> Pick {
        Pick {
            effort: pick.effort.filter(|e| self.takes_effort(&pick.model, e)),
            speed: pick.speed.filter(|s| self.takes_speed(&pick.model, s)),
            ..pick
        }
    }

    /// Whether anything here speaks of `model`: its account told it, its settings or its
    /// catalog list it. One nothing speaks of (an account's model before its offer is read
    /// again, after a restart) is no proof it lacks a speed.
    pub fn knows(&self, model: &str) -> bool {
        if self.told(model).is_some() {
            return true;
        }
        match server_models(self.config) {
            Some(list) => list.iter().any(|m| m.id == model),
            None => catalog(self.config.kind).iter().any(|m| m.id == model),
        }
    }

    /// What the provider says of a speed of `model` (Codex's "2x speed, increased usage"):
    /// its own words, shown as they come; None when it says nothing.
    pub fn speed_said(&self, model: &str, speed: &str) -> Option<&'a str> {
        self.told(model)?
            .speeds
            .iter()
            .find(|s| s.id == speed)
            .map(|s| s.about.as_str())
            .filter(|s| !s.is_empty())
    }

    /// What the provider's own model list says of `model` (Claude Code's "Fastest for quick
    /// answers", Codex's description), in plain words (`words::plain`): shown after its name.
    /// None when it says nothing (an API's or a server's list): no words of ours stand in.
    pub fn about(&self, model: &str) -> Option<String> {
        let said = self
            .told(model)
            .map(|m| m.about.as_str())
            .filter(|s| !s.is_empty())?;
        // Owned: the provider's words made plain, a short line per model drawn.
        let plain = crate::words::plain(said);
        // A line that opens on the model's own name ("Opus 5.5: best for...") drops it: every
        // list shows the name just before.
        let name = self.label(model, "");
        let rest = plain
            .strip_prefix(name.as_str())
            .and_then(|r| r.strip_prefix([':', ',']))
            .map(str::trim_start)
            .filter(|r| !r.is_empty());
        Some(match rest {
            // Allocated: the rest of the line, once per model drawn.
            Some(rest) => rest.to_string(),
            None => plain,
        })
    }

    /// The provider's own name for a speed of `model` we have no word of ours for.
    pub fn speed_name(&self, model: &str, speed: &str) -> Option<&'a str> {
        self.told(model)?
            .speeds
            .iter()
            .find(|s| s.id == speed)
            .map(|s| s.name.as_str())
            .filter(|s| !s.is_empty())
    }

    /// `model`'s name, short (`model_label`): an alias as the model it stands for on this
    /// account (`opus` as "Opus 5.5"), a model no family of ours names as its CLI shows it.
    pub fn label(&self, model: &str, demo: &str) -> String {
        // The user's own name for it first, whichever id names it here (an alias before the
        // account is read, the full id after).
        let own = self.config.own_models.iter().flat_map(|o| &o.names);
        if let Some((_, name)) = own
            .into_iter()
            .find(|(id, _)| *id == model || self.same(id, model))
        {
            // Copied: the label is drawn where it is made.
            return name.clone();
        }
        // An agent's model by the name it gave it, in plain words.
        let agent_name = self
            .config
            .kind
            .speaks_acp()
            .then_some(self.config.agent.as_ref())
            .flatten()
            .and_then(|a| a.models.iter().find(|m| m.id == model))
            .and_then(|m| m.name.as_deref());
        if let Some(name) = agent_name {
            // Allocated: its words made plain, drawn where they are made (a short name).
            return crate::words::plain(name);
        }
        let Some(m) = self.told(model) else {
            return model_label(model, demo);
        };
        let resolved = if m.model.is_empty() { model } else { &m.model };
        // An alias resolves to the model, not to its window: the window stays in the name.
        let window = model
            .strip_suffix(']')
            .and_then(|r| r.rsplit_once('['))
            .filter(|_| !resolved.ends_with(']'))
            .map(|(_, w)| w);
        let name = model_label(resolved, demo);
        if name == resolved && !m.name.is_empty() {
            return crate::words::plain(&m.name);
        }
        match window {
            // Allocated: the name with its window ("Sonnet 5.5 1M"), made where it is drawn.
            Some(w) => format!("{name} {}", w.to_uppercase()),
            None => name,
        }
    }
}

#[cfg(test)]
mod tests;
