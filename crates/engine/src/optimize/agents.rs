//! The coding agents that may optimize the instructions: those that read and write files (an
//! account's CLI, an agent), each on its best model by the tier its catalog declares, at a high
//! effort where the model takes one, the conversation's own connector first,
//! then the accounts, then the agents, in the settings' order; those that can take a long turn
//! now before the others, which stay offered (the user may choose one all the same).

use alpaa_core::Pick;

use super::Agent;
use crate::Inner;
use crate::config::{ConnectorConfig, ConnectorKind};
use crate::connect::Offering;
use crate::conversations::now_ms;

/// A window used this far is too near its line for a long turn: the next agent goes first.
const NEARLY_FULL: f32 = 0.9;

/// The effort the work runs at, where its model takes it: a long rewrite that must lose no rule.
/// The conversation's own effort on the same model stays where it is higher.
const EFFORT: &str = "high";

impl Inner {
    /// The agents for conversation `id`, the one the action takes first at the head.
    pub(crate) fn optimize_agents(&self, id: &str) -> Vec<Agent> {
        let own_pick = self.pick_of(id);
        let own = own_pick.as_ref().map(|p| p.connector.as_str());
        // Copied out of the settings' lock: what follows takes other locks (a few connectors).
        let mut coding: Vec<ConnectorConfig> = self
            .config
            .read()
            .connectors
            .iter()
            .filter(|c| c.kind.is_account() || c.kind == ConnectorKind::Agent)
            .cloned()
            .collect();
        // Stable: the settings' order within each rank.
        coding.sort_by_key(|c| (own != Some(c.id.as_str()), !c.kind.is_account()));
        // The demo's own model says so, in the interface's language (`connect::model_label`).
        let demo = match crate::lang::current() {
            crate::lang::Lang::Fr => "Démo",
            crate::lang::Lang::En => "Demo",
        };
        let now = now_ms();
        // Allocated: one entry per coding agent, a few.
        let mut out: Vec<Agent> = Vec::with_capacity(coding.len());
        for c in &coding {
            // Shared out of the usage book: what the connector was told it offers.
            let offer = self.usage.lock().offered(&c.id);
            let o = Offering::with_offer(c, offer.as_deref());
            let Some(model) = o.best_model() else {
                continue;
            };
            let full = self.usage.lock().get(&c.id).is_some_and(|u| {
                u.top_window_for(model, now)
                    .is_some_and(|(_, w)| w.used >= NEARLY_FULL)
            });
            // The conversation's own effort on this same model where it is higher (`max` stays).
            let levels = o.efforts(model);
            let rank = |e: &str| levels.iter().position(|l| *l == e);
            let higher = own_pick
                .as_ref()
                .filter(|p| p.connector == c.id && o.same(&p.model, model))
                .and_then(|p| p.effort.as_deref())
                .filter(|e| rank(e).is_some_and(|r| rank(EFFORT).is_none_or(|h| r > h)));
            let pick = Pick {
                // Owned: the pick names its connector and model.
                connector: c.id.clone(),
                model: model.to_string(),
                // Owned: the pick names its effort (one short word).
                effort: higher
                    .or_else(|| o.takes_effort(model, EFFORT).then_some(EFFORT))
                    .map(str::to_string),
                speed: None,
            };
            let ready = self.usable_for(&pick) && !full;
            out.push(Agent {
                // Allocated: the menu's line, once per look.
                label: format!("{} ({})", o.label(model, demo), c.name),
                pick,
                ready,
            });
        }
        // Stable: those ready first, each rank in its order.
        out.sort_by_key(|a| !a.ready);
        out
    }
}
