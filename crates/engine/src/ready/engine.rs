//! What the engine does with the ready-made agents beside resolving them: what each runs on now
//! for a front end that cannot resolve it (`Now`), a conversation started as one from the command
//! line (`apply_agent`), and what the user changes of one (`set_ready_agent`).

use alpaa_core::{Mode, Pick};
use serde::{Deserialize, Serialize};

use super::{Agent, Changed, for_new, resolve};

/// What a ready-made agent runs on now for a new conversation (`for_new`), as the PC tells a
/// front end that cannot resolve it (the phone's page): its name, and its connector and model
/// (None: nothing can run it).
#[derive(Serialize, Deserialize)]
pub struct Now {
    pub name: String,
    pub pick: Option<Pick>,
}

impl crate::Engine {
    /// What each ready-made agent runs on now for a new conversation (`Now`).
    pub fn ready_now(&self) -> Vec<Now> {
        // Read before the settings' lock: both read the settings.
        let views = self.inner.connector_views();
        let cfg = self.inner.config.read();
        // Owned: the answer travels to the front end, four agents.
        Agent::ALL
            .into_iter()
            .map(|agent| Now {
                name: agent.name().to_string(),
                pick: for_new(&cfg, agent, &views).map(|(pick, _)| pick),
            })
            .collect()
    }

    /// Conversation `id` as ready-made agent `name` starts one, for the user's own run of the
    /// command line (`a1pa-tui run -p`): the model its rule finds for the conversation's own
    /// pick (kept when nothing can run it), or `pick`, the model named on the line, which wins
    /// with its own effort as beside `start_chat`'s `agent`, always in Full access.
    /// The default of new conversations is left as it is. Nothing for a
    /// name of no agent.
    pub fn apply_agent(&self, id: &str, name: &str, pick: Option<Pick>) {
        let Some(agent) = Agent::named(name) else {
            return;
        };
        // Read before the settings' lock: both read the settings.
        let (views, own) = (self.inner.connector_views(), self.inner.pick_of(id));
        let found = {
            let cfg = self.inner.config.read();
            resolve(&cfg, agent, own.as_ref(), &views).map(|(pick, _)| pick)
        };
        let pick = pick.or(found);
        self.inner.convs.lock().update(id, |m| {
            if let Some(pick) = pick {
                m.pick = Some(pick);
                // Chosen on the user's gesture: it wins over a project tied before it.
                m.to_project = false;
                m.by_hand = true;
            }
            // Written as a child's is (`start_child`): a1pa set it, no plan waits to run after
            // the agent's turns.
            m.mode = Some(Mode::Full);
            m.plan = None;
        });
        self.inner.emit_conversations();
    }

    /// Sets what the user changed of ready-made agent `changed.name` (changing nothing, its line
    /// goes from the file): what it was, for an undo. Nothing is written when nothing changes.
    pub fn set_ready_agent(&self, changed: Changed) -> Option<Changed> {
        let changed = changed.settled();
        // Copied: the name it goes by, past the move of the line into the settings.
        let key = changed.name.clone();
        let named = |c: &Changed| c.name.trim().eq_ignore_ascii_case(key.trim());
        let cfg = self.inner.config.read();
        let was = cfg.agents.iter().find(|c| named(c));
        let same = match was {
            Some(was) => *was == changed,
            None => changed.is_default(),
        };
        // Copied: what it was outlives the settings' lock, for the undo.
        let was = was.cloned();
        drop(cfg);
        if !same {
            self.inner.set_config(|c| {
                // In its place: the file keeps its order.
                match c.agents.iter().position(&named) {
                    Some(at) if changed.is_default() => _ = c.agents.remove(at),
                    Some(at) => c.agents[at] = changed,
                    None if changed.is_default() => {}
                    None => c.agents.push(changed),
                }
            });
        }
        // Nothing written, nothing to undo.
        was.filter(|_| !same)
    }
}
