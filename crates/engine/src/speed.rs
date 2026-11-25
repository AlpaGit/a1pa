//! The speed of a conversation's model (docs/CONNECTORS.md §7): normal, then fast and ultrafast
//! where the model declares them (`connect::Offering::speeds`, a capability, never a provider's
//! name). It lives in the conversation's pick (`Pick::speed`), like the effort: changing it is no
//! change of model, and touches nothing that precedes the view (docs/MEMORY.md §6). Its words are
//! here, the same in every interface: its names, what it costs, and why a turn ran slower than
//! asked.

use std::sync::Arc;

use alpaa_core::{FAST, Pick, ULTRAFAST};

use crate::config::ConnectorKind;
use crate::connect::Offering;
use crate::{Engine, Inner};

crate::texts! {
    speed_title { fr: "Vitesse", en: "Speed" }
    speed_normal { fr: "Normal", en: "Normal" }
    speed_fast { fr: "Rapide", en: "Fast" }
    speed_ultrafast { fr: "Ultra rapide", en: "Ultrafast" }
    /// The model's name with its speed, where only words can say it (a tooltip, a phone).
    speed_with { fr: "{model}, {speed}", en: "{model}, {speed}" }
    speed_costs_times {
        fr: "{speed} coûte {times} fois le prix normal.",
        en: "{speed} costs {times} times the normal price.",
    }
    speed_costs_credits {
        fr: "{speed} passe par les crédits d'usage du compte, hors des limites du plan.",
        en: "{speed} is paid from the account's usage credits, outside the plan's limits.",
    }
    speed_costs_plan_fast {
        fr: "Rapide compte 2,5 fois l'usage du plan, 2 fois sur des crédits achetés.",
        en: "Fast counts 2.5 times the plan's usage, 2 times on purchased credits.",
    }
    speed_costs_plan_ultrafast {
        fr: "Ultra rapide compte 8 fois l'usage du plan, 6 fois sur des crédits achetés.",
        en: "Ultrafast counts 8 times the plan's usage, 6 times on purchased credits.",
    }
    speed_ran_slower {
        fr: "{speed} n'a pas servi à ce tour : {why}",
        en: "{speed} did not run this turn: {why}",
    }
    why_credits {
        fr: "les crédits d'usage du compte sont coupés (claude.ai, Réglages, Usage).",
        en: "the account's usage credits are off (claude.ai, Settings, Usage).",
    }
    why_credits_out {
        fr: "les crédits d'usage du compte sont épuisés (claude.ai, Réglages, Usage).",
        en: "the account's usage credits ran out (claude.ai, Settings, Usage).",
    }
    why_direct_only {
        fr: "il ne passe que par l'API d'Anthropic en direct.",
        en: "it only runs on Anthropic's own API.",
    }
    why_cooldown {
        fr: "sa propre limite est atteinte, il revient tout seul.",
        en: "it reached its own rate limit, and comes back on its own.",
    }
    why_not_allowed {
        fr: "le compte ou son organisation ne le permet pas.",
        en: "the account or its organization does not allow it.",
    }
    why_unchecked {
        fr: "Claude Code n'a pas pu vérifier qu'il est disponible.",
        en: "Claude Code could not check it is available.",
    }
    why_served_normal {
        fr: "le fournisseur l'a servi à la vitesse normale.",
        en: "the provider served it at the normal speed.",
    }
}

/// A speed's name: ours for the speeds every connector names, else the provider's own (`said`),
/// else its word as it comes.
pub fn name<'a>(speed: Option<&'a str>, said: Option<&'a str>) -> &'a str {
    match speed {
        None => speed_normal(),
        Some(FAST) => speed_fast(),
        Some(ULTRAFAST) => speed_ultrafast(),
        Some(other) => said.unwrap_or(other),
    }
}

/// The speed after `current` for `model`: the next one up among those it declares, and after the
/// fastest, normal (None). One it does not declare starts again from normal.
pub fn next_speed(o: &Offering<'_>, model: &str, current: Option<&str>) -> Option<String> {
    let speeds = o.speeds(model);
    let next = match current.and_then(|c| speeds.iter().position(|s| *s == c)) {
        Some(k) => speeds.get(k + 1),
        None if current.is_some() => None,
        None => speeds.first(),
    };
    // Owned: the pick keeps the speed (one short word).
    next.map(|s| s.to_string())
}

/// What a speed costs, in one line, as each route bills it (each provider's documentation, read
/// 2026-11-09): a multiple of the list price on an API key, usage credits on a Claude account,
/// a multiple of the plan's usage on a ChatGPT account. None: nothing known (a server, an
/// agent), or normal. Allocated: one line, made where it is drawn (the panel's tooltip, the phone's
/// line once per connection); the fixed ones are copied, as the others are filled in.
pub fn price_line(o: &Offering<'_>, model: &str, speed: &str) -> Option<String> {
    let named = name(Some(speed), o.speed_name(model, speed));
    match o.config.kind {
        ConnectorKind::AnthropicApi | ConnectorKind::OpenaiApi | ConnectorKind::Demo => {
            let times = alpaa_connectors::speed_times_for(
                model,
                Some(speed),
                alpaa_connectors::Day::today(),
            );
            (times > 1).then(|| {
                speed_costs_times()
                    .replace("{speed}", named)
                    .replace("{times}", &times.to_string())
            })
        }
        ConnectorKind::AnthropicAccount => {
            (speed == FAST).then(|| speed_costs_credits().replace("{speed}", named))
        }
        ConnectorKind::ChatgptAccount => match speed {
            FAST => Some(speed_costs_plan_fast().to_string()),
            ULTRAFAST => Some(speed_costs_plan_ultrafast().to_string()),
            // A tier we have no word of: what Codex says of it, as it says it.
            _ => o.speed_said(model, speed).map(crate::words::plain),
        },
        // A Google account tells no speeds.
        ConnectorKind::Server | ConnectorKind::Agent | ConnectorKind::GoogleAccount => None,
    }
}

/// Why a turn ran slower than asked, in one line: the provider's reason in our words (the values
/// of `fast_mode_disabled_reason` in Claude Code's SDK message types, and `out_of_credits` for its
/// notice that credits ran out during the turn), or that it served it at the normal speed.
pub fn ran_slower(asked: &str, why: Option<&str>) -> String {
    let why = match why {
        Some("extra_usage_disabled") => why_credits(),
        Some("out_of_credits") => why_credits_out(),
        Some("cooldown") => why_cooldown(),
        Some("not_first_party") => why_direct_only(),
        Some(
            "free" | "preference" | "model_not_allowed" | "disabled_by_env" | "sdk_opt_in_required",
        ) => why_not_allowed(),
        Some("network_error" | "pending" | "unknown") => why_unchecked(),
        _ => why_served_normal(),
    };
    speed_ran_slower()
        .replace("{speed}", name(Some(asked), None))
        .replace("{why}", why)
}

impl Inner {
    /// `pick` as a call can run it: a speed its model no longer declares (what an account offers
    /// changed, a pick written elsewhere) is left out, never sent to be refused. A model nothing
    /// here speaks of yet (an account's, before its offer is read again) keeps its speed: its
    /// provider decides, and says what it served. The effort is always a real level of the
    /// model, sent by its name: the one chosen where the model takes it, else its default level
    /// (`Offering::effort_in_force`); none for a model known to take none.
    pub(crate) fn runnable(&self, mut pick: Pick) -> Pick {
        let cfg = self.config.read();
        let Some(c) = cfg.connector(&pick.connector) else {
            return pick;
        };
        // A server's model picked under a path its settings no longer hold (`models/…`, before
        // its list was read under the documented ids): the id they hold it by.
        if let Some(held) = crate::servers::held_as(c, &pick.model)
            && held != pick.model
        {
            // Owned: the call's pick keeps it (one short id).
            pick.model = held.to_string();
        }
        let offer = self.usage.lock().offered(&pick.connector);
        let offered = offer.as_deref().map_or(&[][..], |o| o.models.as_slice());
        let o = Offering { config: c, offered };
        if let Some(speed) = pick.speed.as_deref()
            && !o.takes_speed(&pick.model, speed)
            && o.knows(&pick.model)
        {
            tracing::debug!("speed {speed} not offered by {}: normal", pick.model);
            pick.speed = None;
        }
        if o.takes_efforts(&pick.model) {
            // Owned: the call's pick keeps it (one short word).
            pick.effort = o
                .effort_in_force(&pick.model, pick.effort.as_deref())
                .map(str::to_string);
        } else if o.knows(&pick.model) {
            pick.effort = None;
        }
        pick
    }

    /// What `usage` costs at `speed`, the one the provider served (else the one asked): a fast
    /// request served at the normal speed costs the normal price.
    pub(crate) fn cost_at(
        &self,
        pick: &Pick,
        speed: Option<&str>,
        usage: &alpaa_core::Usage,
    ) -> u64 {
        if speed == pick.speed.as_deref() {
            return (self.pricer)(pick, usage);
        }
        // Cloned once per request served at another speed than asked (rare).
        let ran = Pick {
            speed: speed.map(str::to_string),
            ..pick.clone()
        };
        (self.pricer)(&ran, usage)
    }
}

impl Engine {
    /// Sets the speed of conversation `id`'s model (None: normal), or of the model new
    /// conversations start on when none is shown. The next call takes it; what waited for an
    /// answer is tried again, as a pick does (a refused request costs nothing).
    pub fn set_speed(&self, id: Option<&str>, speed: Option<String>) {
        let pick = match id {
            Some(id) => self.inner.pick_of(id),
            None => self.inner.default_pick(),
        };
        let Some(mut pick) = pick else {
            return;
        };
        pick.speed = speed;
        if let Some(id) = id {
            self.inner
                .convs
                .lock()
                // Cloned: the conversation keeps its pick, the settings their own.
                .update(id, |m| m.pick = Some(pick.clone()));
        }
        // New conversations start where the last choice was, as for a model.
        self.inner.set_config_quiet(|c| c.default_pick = Some(pick));
        self.inner.emit_conversations();
        if let Some(id) = id {
            // Shared and owned: the task outlives this call.
            let (inner, id) = (Arc::clone(&self.inner), id.to_string());
            self.inner.rt.spawn(async move { inner.picked(&id) });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::config::{ConnectorKind, Paths};
    use crate::{Options, demo};

    #[test]
    fn both_languages_carry_the_same_placeholders() {
        fn holes(s: &str) -> Vec<&str> {
            let mut v: Vec<&str> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h))
                .collect();
            v.sort_unstable();
            v
        }
        for (name, fr, en) in super::ALL {
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}: placeholders differ");
        }
    }

    /// Normal, then each speed the model declares, then normal again; a model that declares none
    /// stays normal; one it does not declare goes back to normal.
    #[test]
    fn the_speed_goes_round_what_the_model_declares() {
        let api = crate::connect::tests::of(ConnectorKind::OpenaiApi);
        let o = Offering::settings(&api);
        let mut at = None;
        let mut seen = Vec::new();
        for _ in 0..3 {
            at = next_speed(&o, "gpt-6-astra", at.as_deref());
            seen.push(at.clone());
        }
        assert_eq!(
            seen,
            [
                Some("fast".to_string()),
                Some("ultrafast".to_string()),
                None
            ]
        );
        assert_eq!(next_speed(&o, "gpt-6-luna", Some("fast")), None);
        assert_eq!(next_speed(&o, "gpt-6-luna", Some("warp")), None);
        let anthropic = crate::connect::tests::of(ConnectorKind::AnthropicApi);
        let o = Offering::settings(&anthropic);
        assert_eq!(
            next_speed(&o, "claude-sonnet-5-5", None),
            None,
            "none declared"
        );
    }

    /// What a speed costs, as each route bills it.
    #[test]
    fn a_speeds_price_in_one_line() {
        crate::lang::set(crate::lang::Lang::En);
        let api = crate::connect::tests::of(ConnectorKind::OpenaiApi);
        assert_eq!(
            price_line(&Offering::settings(&api), "gpt-6-astra", ULTRAFAST).as_deref(),
            Some("Ultrafast costs 6 times the normal price.")
        );
        let claude = crate::connect::tests::of(ConnectorKind::AnthropicAccount);
        assert!(
            price_line(&Offering::settings(&claude), "opus", FAST)
                .is_some_and(|l| l.contains("usage credits"))
        );
        let server = crate::connect::tests::of(ConnectorKind::Server);
        assert_eq!(price_line(&Offering::settings(&server), "m", FAST), None);
        assert_eq!(
            ran_slower(FAST, Some("extra_usage_disabled")),
            "Fast did not run this turn: the account's usage credits are off (claude.ai, Settings, Usage)."
        );
    }

    /// The speed goes in the conversation's pick and in the default one; the model stays.
    #[test]
    fn a_speed_is_kept_in_the_pick() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (e, _rx) = Engine::start_on(
            rt.handle().clone(),
            Options {
                paths: Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        e.add_connector(demo::connector());
        let id = e.create().id;
        e.set_pick(
            &id,
            alpaa_core::Pick {
                connector: demo::connector().id,
                model: demo::MODEL.into(),
                effort: Some("high".into()),
                speed: None,
            },
        );
        let pick_of = |e: &Engine| {
            e.conversations()
                .into_iter()
                .find(|m| m.id == id)
                .and_then(|m| m.pick)
                .unwrap()
        };
        e.set_speed(Some(&id), Some(FAST.into()));
        let pick = pick_of(&e);
        assert_eq!(pick.speed.as_deref(), Some(FAST));
        assert_eq!(
            (pick.model.as_str(), pick.effort.as_deref()),
            (demo::MODEL, Some("high"))
        );
        assert_eq!(
            e.config().default_pick.and_then(|p| p.speed).as_deref(),
            Some(FAST)
        );
        e.set_speed(Some(&id), None);
        assert_eq!(pick_of(&e).speed, None);
    }
}
