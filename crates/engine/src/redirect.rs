//! Permanent model redirection rules (`[[redirect]]` in `config.toml`): any request for a model
//! (account-agnostic: either a model family such as `opus` or `fable`, or a specific model id
//! such as `claude-opus-5`) is always replaced by a specific connector and model (and optionally
//! a fixed effort). Active independently of the threshold-based automatic switch, so users can
//! always route a model across providers or pin it to a precise account.

use alpaa_connectors::Offer;
use alpaa_core::Pick;
use serde::{Deserialize, Serialize};

use crate::config::{Config, ConnectorConfig};
use crate::connect::{self, Offering};
use crate::{ConnectorView, Engine, Inner};

/// Why a turn moved through a permanent model redirect (`Mark::why`, `marks::switch_why`).
pub const WHY: &str = "model redirect";

/// Texts shared by the window and the terminal, in French and in English.
pub mod said {
    crate::texts! {
        title { fr: "Redirections de modèles", en: "Model redirects" }
        body {
            fr: "Remplace toujours un modèle demandé, quel que soit le compte, par un compte et un modèle précis.",
            en: "Always replaces a requested model, regardless of the account, with a specific account and model.",
        }
        empty {
            fr: "Aucune redirection. Choisis un modèle d'entrée et le compte avec le modèle qui le remplacent toujours.",
            en: "No redirects. Pick an input model and the account and model that always replace it.",
        }
        add { fr: "Ajouter une redirection", en: "Add a redirect" }
        confirm_add { fr: "Ajouter", en: "Add" }
        cancel { fr: "Annuler", en: "Cancel" }
        from_label { fr: "Modèle d'entrée", en: "Input model" }
        from_placeholder { fr: "Choisir un modèle d'entrée", en: "Choose an input model" }
        to_label { fr: "Remplacer par", en: "Replace with" }
        to_placeholder { fr: "Choisir un compte et un modèle", en: "Choose an account and model" }
        replaced_by { fr: "remplacé par", en: "replaced by" }
        families { fr: "Gammes (toutes versions)", en: "Families (all versions)" }
        models { fr: "Modèles précis", en: "Specific models" }
        all_versions { fr: "{model} (toutes versions)", en: "{model} (all versions)" }
        effort_label { fr: "Effort", en: "Effort" }
        effort_labeled { fr: "Effort : {effort}", en: "Effort: {effort}" }
        effort_keep { fr: "Conserver", en: "Keep" }
        remove { fr: "Retirer cette redirection", en: "Remove this redirect" }
        removed { fr: "Redirection retirée", en: "Redirect removed" }
        removed_many { fr: "{n} redirections retirées", en: "{n} redirects removed" }
        enabled { fr: "Active", en: "Active" }
        paused { fr: "En pause", en: "Paused" }
        gone { fr: "Connecteur retiré", en: "Connector removed" }
        count_none { fr: "Aucune", en: "None" }
        count_one { fr: "1 active", en: "1 active" }
        count_many { fr: "{n} actives", en: "{n} active" }
        count_total { fr: "{active} sur {total}", en: "{active} of {total}" }
        palette_enable {
            fr: "Redirection : activer {from} vers {to}",
            en: "Redirect: enable {from} to {to}",
        }
        palette_disable {
            fr: "Redirection : mettre en pause {from} vers {to}",
            en: "Redirect: pause {from} to {to}",
        }
        key_toggle { fr: "activer ou mettre en pause", en: "enable or pause" }
        key_add { fr: "ajouter", en: "add" }
        key_remove { fr: "retirer", en: "remove" }
        key_effort { fr: "effort", en: "effort" }
        key_choose { fr: "choisir", en: "choose" }
        key_back { fr: "retour", en: "back" }
    }
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

/// One permanent model redirection rule, kept in `config.toml` as `[[redirect]]`.
/// Cloned with the settings it belongs to and when sent across the host protocol.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelRedirect {
    /// Input model id or family name, account-agnostic (for example `opus`, `fable`,
    /// `claude-opus-5`, `gpt-6.2-sol`).
    pub from: String,
    /// Target connector id (for example `google-3`).
    pub connector: String,
    /// Target model id on `connector` (for example `gemini-4-neon`).
    pub model: String,
    /// Optional fixed reasoning effort on the target model; None keeps the requested effort where
    /// the target model supports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Whether this rule is active (true by default, omitted on disk when true).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
    /// Fields a newer version wrote in this rule, preserved as written.
    #[serde(flatten, default)]
    pub more: toml::Table,
}

impl Default for ModelRedirect {
    fn default() -> ModelRedirect {
        ModelRedirect {
            from: String::new(),
            connector: String::new(),
            model: String::new(),
            effort: None,
            enabled: true,
            more: toml::Table::new(),
        }
    }
}

impl ModelRedirect {
    /// Builds an active rule with no extra fields from a newer version.
    pub fn new(
        from: String,
        connector: String,
        model: String,
        effort: Option<String>,
    ) -> ModelRedirect {
        ModelRedirect {
            from,
            connector,
            model,
            effort,
            ..ModelRedirect::default()
        }
    }

    /// Whether all required fields are filled.
    pub fn is_valid(&self) -> bool {
        !self.from.trim().is_empty()
            && !self.connector.trim().is_empty()
            && !self.model.trim().is_empty()
    }
}

/// Reads `[[redirect]]` leniently: malformed entries are skipped and logged, duplicate input keys
/// keep the first rule (matching `resolve` precedence), and valid rules preserve any unknown
/// fields from a newer version in `more`.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Vec<ModelRedirect>, D::Error> {
    let list = Vec::<toml::Value>::deserialize(d)?;
    // Allocated once at settings load: the user's redirect rules (typically a handful).
    let mut out: Vec<ModelRedirect> = Vec::with_capacity(list.len());
    for v in list {
        if !v.is_table() {
            tracing::warn!("a model redirect of the settings file is no table");
            continue;
        }
        match ModelRedirect::deserialize(v) {
            Ok(r) if r.is_valid() => {
                let key = normalize(&r.from);
                if out
                    .iter()
                    .any(|kept| normalize(&kept.from).eq_ignore_ascii_case(key))
                {
                    tracing::warn!(
                        "duplicate model redirect for {key} in settings file, keeping the first"
                    );
                    continue;
                }
                out.push(r);
            }
            Ok(_) => {
                tracing::warn!("a model redirect of the settings file is missing a field");
            }
            Err(e) => {
                tracing::warn!("a model redirect of the settings file does not read: {e}");
            }
        }
    }
    Ok(out)
}

/// A change to the model redirection rules, shared by the window, the terminal and the host.
/// Keyed by normalized `from` so concurrent edits across interfaces never target the wrong row.
/// Cloned when carried by UI closures or sent over the host protocol.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RedirectChange {
    /// Adds a rule, or updates an existing rule with the same normalized `from`.
    Add(ModelRedirect),
    /// Updates specific fields of the rule matching `key` without clobbering untouched fields.
    Update {
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<(String, String)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<Option<String>>,
    },
    /// Turns the rule matching `from` on or off.
    SetEnabled { from: String, enabled: bool },
    /// Removes the rule matching `from`.
    Remove { from: String },
    /// Restores a previously removed rule near `index` (Undo).
    Restore { index: usize, rule: ModelRedirect },
}

fn clean_effort(effort: Option<&str>) -> Option<String> {
    effort
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_string)
}

impl RedirectChange {
    /// Applies this change to `cfg` (on the engine, or on a front end's local copy).
    pub fn apply(&self, cfg: &mut Config) {
        match self {
            RedirectChange::Add(rule) => {
                if !rule.is_valid() {
                    return;
                }
                let key = normalize(&rule.from);
                if let Some(old) = cfg
                    .redirects
                    .iter_mut()
                    .find(|r| normalize(&r.from).eq_ignore_ascii_case(key))
                {
                    // Cloned: the settings take ownership of the updated rule's fields.
                    old.from = rule.from.trim().to_string();
                    old.connector = rule.connector.trim().to_string();
                    old.model = rule.model.trim().to_string();
                    old.effort = clean_effort(rule.effort.as_deref());
                    old.enabled = rule.enabled;
                } else {
                    // Cloned: the settings take ownership of the new rule.
                    let mut clean = rule.clone();
                    clean.from = clean.from.trim().to_string();
                    clean.connector = clean.connector.trim().to_string();
                    clean.model = clean.model.trim().to_string();
                    clean.effort = clean_effort(clean.effort.as_deref());
                    cfg.redirects.push(clean);
                }
            }
            RedirectChange::Update {
                key,
                from,
                target,
                effort,
            } => {
                let norm_key = normalize(key);
                let Some(pos) = cfg
                    .redirects
                    .iter()
                    .position(|r| normalize(&r.from).eq_ignore_ascii_case(norm_key))
                else {
                    return;
                };
                if let Some(new_from) = from {
                    let trimmed = new_from.trim();
                    if trimmed.is_empty() {
                        return;
                    }
                    // Owned: the edited rule keeps its new input key.
                    cfg.redirects[pos].from = trimmed.to_string();
                }
                if let Some((connector, model)) = target {
                    let (c, m) = (connector.trim(), model.trim());
                    if c.is_empty() || m.is_empty() {
                        return;
                    }
                    // Owned: the edited rule keeps its new target connector and model.
                    cfg.redirects[pos].connector = c.to_string();
                    cfg.redirects[pos].model = m.to_string();
                }
                if let Some(eff) = effort {
                    cfg.redirects[pos].effort = clean_effort(eff.as_deref());
                }
                // Keep input keys unique: if `from` changed to match another row, drop the older
                // duplicate while keeping `pos`.
                if from.is_some() {
                    // Cloned: normalized key outlives the mutable retain over `cfg.redirects`.
                    let final_key = normalize(&cfg.redirects[pos].from).to_string();
                    let mut k = 0;
                    cfg.redirects.retain(|r| {
                        let stay = k == pos || !normalize(&r.from).eq_ignore_ascii_case(&final_key);
                        k += 1;
                        stay
                    });
                }
            }
            RedirectChange::SetEnabled { from, enabled } => {
                let key = normalize(from);
                if let Some(r) = cfg
                    .redirects
                    .iter_mut()
                    .find(|r| normalize(&r.from).eq_ignore_ascii_case(key))
                {
                    r.enabled = *enabled;
                }
            }
            RedirectChange::Remove { from } => {
                let key = normalize(from);
                cfg.redirects
                    .retain(|r| !normalize(&r.from).eq_ignore_ascii_case(key));
            }
            RedirectChange::Restore { index, rule } => {
                if !rule.is_valid() {
                    return;
                }
                let key = normalize(&rule.from);
                if cfg
                    .redirects
                    .iter()
                    .any(|r| normalize(&r.from).eq_ignore_ascii_case(key))
                {
                    return;
                }
                let at = (*index).min(cfg.redirects.len());
                // Cloned: the restored rule returns into the settings vector.
                cfg.redirects.insert(at, rule.clone());
            }
        }
    }
}

/// Strips a leading `models/` path (Google Gemini) and a trailing `[...]` context-window suffix
/// (such as `opus[1m]` or `claude-opus-5[1m]`), returning a borrowed slice.
pub(crate) fn normalize(model: &str) -> &str {
    let bare = crate::servers::bare(model.trim());
    bare.strip_suffix(']')
        .and_then(|rest| rest.rsplit_once('['))
        .filter(|(base, window)| !base.is_empty() && !window.is_empty())
        .map_or(bare, |(base, _)| base)
}

/// Whether `key` names a model family/range (a single ASCII alphabetic word such as `opus`,
/// `fable`, `sonnet`, `haiku`, `sol`, `astra`, `terra`, `luna`, `gemini`), matching every version
/// and alias of that range on any connector. `demo` and `default` stay exact model ids.
pub fn is_family_key(key: &str) -> bool {
    let key = normalize(key);
    !key.is_empty()
        && key.bytes().all(|b| b.is_ascii_alphabetic())
        && !key.eq_ignore_ascii_case("claude")
        && !key.eq_ignore_ascii_case("gpt")
        && !key.eq_ignore_ascii_case("demo")
        && !key.eq_ignore_ascii_case("default")
}

/// Extracts a model's specific redirect range by skipping provider prefixes (`claude`, `gpt`,
/// `gemini`), so `gemini-4-neon` yields `neon`, `gemini-3.8-flash` yields `flash`, `claude-opus-5`
/// yields `opus`, and `gpt-6.1-sol` yields `sol`. Separate from `connect::range`, which keeps
/// `gemini` intact for quota-group billing.
pub(crate) fn range_of(model: &str) -> Option<&str> {
    model
        .split('-')
        .filter(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphabetic()))
        .find(|w| {
            !w.eq_ignore_ascii_case("claude")
                && !w.eq_ignore_ascii_case("gpt")
                && !w.eq_ignore_ascii_case("gemini")
        })
}

/// Resolves `pick` against `rules` and `connectors`, using `offer_of` to resolve provider aliases
/// and validate target efforts/speeds.
///
/// Exact matches (against raw `pick.model` or the model its connector resolves an alias to) take
/// priority over family/range matches (`is_family_key`), and specific sub-ranges (`neon`, `flash`)
/// take priority over broad provider families (`gemini`). Applies at most one step and returns
/// `None` when no enabled rule matches, when the target connector is missing, or when `pick` is
/// already on the target connector, model (including any `[...]` context suffix) and effort.
pub fn resolve<'a>(
    rules: &[ModelRedirect],
    connectors: &'a [ConnectorConfig],
    offer_of: impl Fn(&str) -> Option<&'a Offer>,
    pick: &Pick,
) -> Option<Pick> {
    if rules.is_empty() {
        return None;
    }
    let raw = normalize(&pick.model);
    if raw.is_empty() {
        return None;
    }
    let from_c = connectors.iter().find(|c| c.id == pick.connector);
    let from_offer = from_c.and_then(|c| offer_of(&c.id));
    let resolved_owned = from_c.map(|c| {
        let o = Offering::with_offer(c, from_offer);
        let direct = o.resolved(&pick.model);
        // When `opus[1m]` is not listed separately in the offer, fall back to resolving `opus`.
        let chosen = if direct == pick.model && raw != pick.model.trim() {
            o.resolved(raw)
        } else {
            direct
        };
        normalize(chosen)
    });
    let resolved = resolved_owned.filter(|r| !r.is_empty() && !r.eq_ignore_ascii_case(raw));

    let usable = |r: &&ModelRedirect| {
        r.enabled && r.is_valid() && connectors.iter().any(|c| c.id == r.connector)
    };

    // Pass 1: exact match against a specific (non-family) rule, checking both the raw requested
    // model and the concrete model its connector resolves an alias to.
    let exact = rules.iter().filter(usable).find(|r| {
        let key = normalize(&r.from);
        !is_family_key(key)
            && (key.eq_ignore_ascii_case(raw)
                || resolved.is_some_and(|res| key.eq_ignore_ascii_case(res)))
    });

    // Pass 2: specific family/range match (`opus`, `fable`, `sol`, `neon`, `flash`, ...).
    let family = exact.or_else(|| {
        let raw_range = range_of(raw);
        let res_range = resolved.and_then(range_of);
        rules.iter().filter(usable).find(|r| {
            let key = normalize(&r.from);
            is_family_key(key)
                && (key.eq_ignore_ascii_case(raw)
                    || resolved.is_some_and(|res| key.eq_ignore_ascii_case(res))
                    || raw_range.is_some_and(|rng| rng.eq_ignore_ascii_case(key))
                    || res_range.is_some_and(|rng| rng.eq_ignore_ascii_case(key)))
        })
    });

    // Pass 3: broad provider family fallback (e.g. `gemini` matching any Gemini model).
    let matched = family.or_else(|| {
        let raw_broad = connect::range(raw);
        let res_broad = resolved.and_then(connect::range);
        rules.iter().filter(usable).find(|r| {
            let key = normalize(&r.from);
            is_family_key(key)
                && (raw_broad.is_some_and(|rng| rng.eq_ignore_ascii_case(key))
                    || res_broad.is_some_and(|rng| rng.eq_ignore_ascii_case(key)))
        })
    });

    let rule = matched?;
    let to_c = connectors.iter().find(|c| c.id == rule.connector)?;
    let to_offer = offer_of(&to_c.id);
    let to = Offering::with_offer(to_c, to_offer);

    // Target effort: the rule's fixed effort when supported by the target model, else the
    // requested effort filtered to what the target supports.
    let fixed = rule
        .effort
        .as_deref()
        .filter(|e| !e.is_empty() && to.takes_effort(&rule.model, e));
    let effort = match fixed {
        // Cloned: the target pick owns its fixed effort string.
        Some(e) => Some(e.to_string()),
        // Cloned: carries the requested effort across to the target model.
        None => pick.effort.clone(),
    };
    let target = to.taken(Pick {
        // Cloned: the redirected pick owns its connector, model and speed strings.
        connector: rule.connector.clone(),
        model: rule.model.clone(),
        effort,
        speed: pick.speed.clone(),
    });

    // No-op guard: preserve `[...]` context suffixes (`opus` vs `opus[1m]` are distinct targets),
    // and treat an unsupported fixed effort as keeping the user's effort rather than clearing it.
    let same_target = pick.connector == target.connector
        && (crate::servers::bare(pick.model.trim())
            .eq_ignore_ascii_case(crate::servers::bare(target.model.trim()))
            || to.same(&pick.model, &target.model));
    if same_target && (fixed.is_none() || pick.effort == target.effort) {
        return None;
    }

    Some(target)
}

/// Resolves `pick` using the engine's current settings and known account/key offers.
pub(crate) fn resolve_inner(inner: &Inner, pick: &Pick) -> Option<Pick> {
    // Cloned out of the config lock so the usage book is never locked under it.
    let (rules, connectors): (Vec<ModelRedirect>, Vec<ConnectorConfig>) = {
        let cfg = inner.config.read();
        if cfg.redirects.is_empty() {
            return None;
        }
        (cfg.redirects.clone(), cfg.connectors.clone())
    };
    // Shared offers read once from the usage book (Arc clones, no deep copy).
    let offers: Vec<(String, std::sync::Arc<Offer>)> = {
        let book = inner.usage.lock();
        connectors
            .iter()
            .filter_map(|c| book.offered(&c.id).map(|o| (c.id.clone(), o)))
            .collect()
    };
    resolve(
        &rules,
        &connectors,
        |id| {
            offers
                .iter()
                .find(|(k, _)| k == id)
                .map(|(_, o)| o.as_ref())
        },
        pick,
    )
}

/// An account-agnostic input model option for the settings UI.
/// Cloned when menus capture choices across frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceOption {
    /// Stored in `ModelRedirect::from` (e.g. `"opus"`, `"fable"`, `"claude-opus-5"`).
    pub id: String,
    /// Human-readable label shown in the dropdown.
    pub label: String,
    /// True when this option matches an entire family/range across versions.
    pub family: bool,
}

/// Account-agnostic input choices across all configured `views`: families first (any range that
/// appears as an alias or spans multiple distinct models), then deduplicated concrete models.
pub fn sources(views: &[ConnectorView], demo: &str) -> Vec<SourceOption> {
    // Borrowed normalized model ids and their best display labels across all connectors.
    // Allocated once when the picker opens.
    let mut raw_models: Vec<(String, String)> = Vec::new();
    let mut range_counts: Vec<(String, usize, bool)> = Vec::new();

    for v in views {
        let o = Offering::of(v);
        for m in o.models() {
            let norm = normalize(m);
            if norm.is_empty() {
                continue;
            }
            if !raw_models
                .iter()
                .any(|(id, _)| id.eq_ignore_ascii_case(norm))
            {
                let label = if is_family_key(norm) {
                    connect::model_label(norm, demo)
                } else {
                    o.label(m, demo)
                };
                // Owned: stored in the deduplicated option list returned to the UI.
                raw_models.push((norm.to_string(), label));
                if let Some(rng) = range_of(norm).filter(|r| is_family_key(r)) {
                    let is_alias = norm.eq_ignore_ascii_case(rng);
                    if let Some(entry) = range_counts
                        .iter_mut()
                        .find(|(r, _, _)| r.eq_ignore_ascii_case(rng))
                    {
                        entry.1 += 1;
                        entry.2 |= is_alias;
                    } else {
                        // Owned: the family name outlives this connector's model slice.
                        range_counts.push((rng.to_ascii_lowercase(), 1, is_alias));
                    }
                }
            }
        }
    }

    // Allocated: families plus concrete models, returned once when opening the dropdown.
    let mut out: Vec<SourceOption> = Vec::with_capacity(range_counts.len() + raw_models.len());

    // Families first: any range that is an explicit alias (`opus`, `fable`, `sonnet`, `haiku`) or
    // spans at least two models (`sol`, `astra`, `gemini`, ...).
    for (rng, count, is_alias) in &range_counts {
        if *is_alias || *count >= 2 {
            out.push(SourceOption {
                // Cloned: the option owns its id.
                id: rng.clone(),
                label: said::all_versions().replace("{model}", &family_title(rng, demo)),
                family: true,
            });
        }
    }

    // Concrete models: skip bare family aliases already offered above.
    for (id, label) in raw_models {
        if out
            .iter()
            .any(|f| f.family && f.id.eq_ignore_ascii_case(&id))
        {
            continue;
        }
        out.push(SourceOption {
            id,
            label,
            family: false,
        });
    }

    out
}

/// Capitalizes the display name of a family key (`"opus"` becomes `"Opus"`, `"fable"` becomes
/// `"Fable"`, `"sol"` becomes `"Sol"`).
fn family_title(norm: &str, demo: &str) -> String {
    let base = connect::model_label(norm, demo);
    let mut chars = base.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {
            // Allocated: title-cased family label for display.
            let mut out = String::with_capacity(base.len());
            out.push(c.to_ascii_uppercase());
            out.push_str(chars.as_str());
            out
        }
        _ => base,
    }
}

/// Human label for `from` on a rule row: `"Opus (toutes versions)"` for a family key, or the short
/// model name (`"Opus 5"`, `"Gemini 4 Neon"`) for a concrete model id.
pub fn source_label(from: &str, demo: &str) -> String {
    let norm = normalize(from);
    if is_family_key(norm) {
        said::all_versions().replace("{model}", &family_title(norm, demo))
    } else {
        connect::model_label(norm, demo)
    }
}

/// Human label for a rule's target (`"Gemini 4 Neon, Compte Google 3"`), or the raw id with
/// `"Connecteur retiré"` if the connector was removed.
pub fn target_label(rule: &ModelRedirect, views: &[ConnectorView], demo: &str) -> String {
    match views.iter().find(|v| v.config.id == rule.connector) {
        Some(v) => {
            let model = Offering::of(v).label(&rule.model, demo);
            let account = crate::providers::titled(&v.config);
            // Allocated: combined display label for one rule row.
            format!("{model}, {account}")
        }
        None => {
            let model = connect::model_label(&rule.model, demo);
            // Allocated: fallback display label when the target connector is missing.
            format!("{model}, {}", said::gone())
        }
    }
}

/// Short summary of active redirect rules for settings rows (`"Aucune"`, `"1 active"`,
/// `"2 actives"`, `"1 sur 3"`).
pub fn count_summary(rules: &[ModelRedirect]) -> String {
    let total = rules.len();
    if total == 0 {
        return said::count_none().to_string();
    }
    let active = rules.iter().filter(|r| r.enabled).count();
    if active == total {
        match active {
            1 => said::count_one().to_string(),
            n => said::count_many().replace("{n}", &n.to_string()),
        }
    } else {
        said::count_total()
            .replace("{active}", &active.to_string())
            .replace("{total}", &total.to_string())
    }
}

impl Engine {
    /// Applies a redirect rule change through the single engine path (also exposed over the host).
    pub fn redirect_change(&self, change: RedirectChange) {
        self.set_config(|c| change.apply(c));
    }

    /// Removes the rule matching `from` and returns `(index, removed_rule)` for Undo notices.
    pub fn remove_redirect(&self, from: &str) -> Option<(usize, ModelRedirect)> {
        let key = normalize(from);
        let mut removed = None;
        self.set_config(|c| {
            if let Some(index) = c
                .redirects
                .iter()
                .position(|r| normalize(&r.from).eq_ignore_ascii_case(key))
            {
                removed = Some((index, c.redirects.remove(index)));
            }
        });
        removed
    }
}

#[cfg(test)]
mod tests;
