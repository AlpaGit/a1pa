//! Model selection and usage for calls outside a turn.
use crate::context::Counts;
use crate::limits::Told;
use crate::{Inner, connect};
use alpaa_core::{Event, Pick};

/// A tier of a connector's catalog (`alpaa_connectors::Model`) that a call on the side takes.
pub(crate) enum Tier {
    /// The light model for tool decisions.
    Light,
    /// The middle model: the goal's reviewer.
    Middle,
    /// A title, a commit message: the middle model, else the light one.
    Writer,
}

impl Inner {
    /// The model of `tier` that `connector` offers now (never one its provider no longer
    /// lists), at the tier's effort and normal speed; None: it offers none (a server's models
    /// declare no tier) or it is gone.
    pub(crate) fn tier_pick(&self, connector: &str, tier: Tier) -> Option<Pick> {
        // Shared out of the usage book: what its account or its key's provider told it offers
        // (taken before the settings' lock, never under it).
        let offer = self.usage.lock().offered(connector);
        let cfg = self.config.read();
        let c = cfg.connectors.iter().find(|c| c.id == connector)?;
        let o = connect::Offering::with_offer(c, offer.as_deref());
        let model = match tier {
            Tier::Light => o.light_model(),
            Tier::Middle => o.middle_model(),
            Tier::Writer => o.middle_model().or_else(|| o.light_model()),
        }?;
        // Tool decisions prefer high effort; a model without that level runs at
        // its own default.
        let effort = matches!(tier, Tier::Light)
            .then_some("high")
            .filter(|e| o.takes_effort(model, e));
        // Owned: a pick names its connector, its model and its effort.
        Some(Pick {
            connector: c.id.clone(),
            model: model.to_string(),
            effort: effort.map(str::to_string),
            speed: None,
        })
    }

    /// Whether conversation `id` runs on a server of this machine (`servers::on_machine`): what
    /// reads it on the side (its title, its goal's reviews) runs on its own model
    /// alone where the user set nothing else, and nothing of it leaves the machine.
    pub(crate) fn on_machine(&self, id: &str) -> bool {
        let Some(p) = self.pick_of(id) else {
            return false;
        };
        let p = crate::redirect::resolve_inner(self, &p).unwrap_or(p);
        self.config
            .read()
            .connectors
            .iter()
            .find(|c| c.id == p.connector)
            .is_some_and(crate::servers::on_machine)
    }
}

/// `account`, the usage also seen for the call's spread (`counts`).
pub(crate) fn account_seen(
    inner: &Inner,
    pick: &Pick,
    ev: Event,
    told: &mut Vec<Told>,
    about: crate::tally::About<'_>,
    counts: &mut Counts,
) -> bool {
    if let Event::Usage(u) = &ev {
        counts.see(*u);
    }
    account(inner, pick, ev, told, about)
}

/// Counts what a call with no tool spent (a title, a side question, a commit
/// message: `about`); answers whether it was usage. `told`: the plan windows it told.
pub(crate) fn account(
    inner: &Inner,
    pick: &Pick,
    ev: Event,
    told: &mut Vec<Told>,
    about: crate::tally::About<'_>,
) -> bool {
    match ev {
        Event::Usage(u) => {
            let micros = (inner.pricer)(pick, &u);
            inner.count(pick, pick.speed.as_deref(), u, micros, about);
            true
        }
        Event::Window {
            name,
            used,
            resets_in,
        } => inner.told_window(pick, &name, used, resets_in, told),
        _ => false,
    }
}
