//! The model of the conversation shown, as the terminal changes it: every model its connector
//! offers (what its account told, `alpaa_engine::connect::Offering`), the next or previous one of
//! that connector in a keystroke (Alt+. and Alt+,; Alt+; on a French keyboard), the speed where
//! the model runs at more than one (Alt+F), and the palette's entries for each.

use alpaa_core::Pick;
use alpaa_engine::ConnectorView;
use alpaa_engine::connect::Offering;
use alpaa_engine::picks::{neighbor, ordered};
use alpaa_engine::speed::next_speed;

use super::App;
use super::overlay::Entry;
use crate::port::Port;
use crate::texts;

/// The keys of the next and previous model of the connector, and of the speed, as the help and
/// the palette show them.
pub const STEP_KEY: &str = "Alt+.";
pub const STEP_BACK_KEY: &str = "Alt+,";
pub const SPEED_KEY: &str = "Alt+F";

impl<P: Port> App<P> {
    /// The view of connector `id`.
    pub(crate) fn connector_view(&self, id: &str) -> Option<&ConnectorView> {
        self.connectors.iter().find(|c| c.config.id == id)
    }

    /// A model's name on its connector, short (an alias as the model it stands for).
    pub fn model_name(&self, pick: &Pick) -> String {
        match self.connector_view(&pick.connector) {
            Some(c) => Offering::of(c).label(&pick.model, texts::demo()),
            None => texts::model_label(&pick.model),
        }
    }

    /// Applies preset `name` to the conversation shown (else to what new ones start on).
    pub fn apply_preset(&mut self, name: &str) {
        self.port.apply_preset(self.current.as_deref(), name);
    }

    /// Picks `pick`, the effort and the speed set kept where its model takes them.
    pub fn choose_keeping(&mut self, mut pick: Pick) {
        let was = self.pick();
        if let Some(c) = self.connector_view(&pick.connector) {
            (pick.effort, pick.speed) = was.map_or((None, None), |p| (p.effort, p.speed));
            pick = Offering::of(c).taken(pick);
        }
        self.choose(pick);
    }

    /// The next model of the conversation's connector (`back`: the one before), in the picker's
    /// order; nothing when it has no other.
    pub(crate) fn step_model(&mut self, back: bool) {
        let Some(current) = self.pick() else {
            return;
        };
        let Some(c) = self.connector_view(&current.connector) else {
            return;
        };
        let o = Offering::of(c);
        let models = ordered(&c.config.id, &o.models(), &self.order);
        let Some(next) = neighbor(&models, &current.model, back, |a, b| o.same(a, b)) else {
            return;
        };
        let pick = Pick {
            // Owned: the pick goes to the engine.
            connector: current.connector.clone(),
            model: next.to_string(),
            effort: None,
            speed: None,
        };
        self.choose_keeping(pick);
    }

    /// The next speed of the model shown: each one it runs at, then normal again.
    pub(crate) fn cycle_speed(&mut self) {
        let Some(mut pick) = self.pick() else {
            return;
        };
        let Some(c) = self.connector_view(&pick.connector) else {
            return;
        };
        let o = Offering::of(c);
        if o.speeds(&pick.model).is_empty() {
            return;
        }
        pick.speed = next_speed(&o, &pick.model, pick.speed.as_deref());
        self.choose(pick);
    }

    /// Why the last call of the conversation shown ran slower than the speed it still asks for.
    pub fn slower_line(&self) -> Option<String> {
        let asked = self.pick()?.speed?;
        let (speed, why) = self.thread()?.slower.as_ref()?;
        (*speed == asked).then(|| alpaa_engine::speed::ran_slower(speed, why.as_deref()))
    }

    /// The words after the model's name on the composer's card: the effort in force (always a
    /// real level, its default one when none is chosen), and the speed when it is not normal.
    pub fn pick_words(&self, pick: &Pick) -> Vec<String> {
        let mut out = Vec::new();
        let level = self
            .connector_view(&pick.connector)
            .and_then(|c| Offering::of(c).effort_in_force(&pick.model, pick.effort.as_deref()));
        if let Some(effort) = level {
            // Owned: the card draws them as spans (two words at most).
            out.push(alpaa_engine::effort::word(effort).to_string());
        }
        if let Some(sp) = pick.speed.as_deref() {
            let said = self
                .connector_view(&pick.connector)
                .and_then(|c| Offering::of(c).speed_name(&pick.model, sp));
            out.push(alpaa_engine::speed::name(Some(sp), said).to_lowercase());
        }
        out
    }

    /// Whether the model shown runs at more than one speed.
    pub fn has_speeds(&self) -> bool {
        self.pick().is_some_and(|p| {
            self.connector_view(&p.connector)
                .is_some_and(|c| !Offering::of(c).speeds(&p.model).is_empty())
        })
    }

    /// The palette's entries for the model shown, found once words are typed (the help lists
    /// their keys), each where it does something: the next and previous model of its connector
    /// where it has another, its speeds, then each other model of that connector.
    pub fn model_entries(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        // The children of the conversation shown, first: its track, a key away.
        if let Some(id) = self.current.as_deref() {
            for (child, _) in self.track_of(id) {
                // Copied: the entry outlives the list's borrow (a few children at most); it
                // opens the child's latest branch.
                out.push(Entry::Conversation(Box::new(child.latest.clone())));
            }
        }
        // There even when the conversation's connector is gone, when a preset helps most.
        // The wake-ups of the conversation shown, each paused or resumed and stopped in a line
        // (`wake`).
        if let Some(m) = self.current.as_ref().and_then(|id| self.meta(id)) {
            use alpaa_engine::wake::said;
            for w in &m.wakes {
                let words = match w.paused {
                    true => said::wake_resume_entry(),
                    false => said::wake_pause_entry(),
                };
                // Owned: the entry keeps the name it pauses or resumes and its words.
                out.push(Entry::PauseWake(
                    w.name.clone(),
                    !w.paused,
                    words.replace("{name}", &w.name),
                ));
                // Owned: the entry keeps the name it stops and its words.
                out.push(Entry::Wake(
                    w.name.clone(),
                    alpaa_engine::wake::said::wake_stop_entry().replace("{name}", &w.name),
                ));
            }
        }
        // Its background work, read or stopped in a line (`jobs`).
        self.job_entries(&mut out);
        // Its project's scripts, run, stopped or read in a line (`scripts`).
        self.script_entries(&mut out);
        // The rooms' gestures for the conversation shown (`rooms`).
        for (g, words) in self.room_gestures() {
            out.push(Entry::Room(g, words));
        }
        // The user's presets, each applied in a line, and the choice saved as one.
        for (_, p) in alpaa_engine::presets::usable_among(&self.order.presets, &self.connectors) {
            // Owned: the entry keeps the name it applies and its words.
            out.push(Entry::Preset(
                Some(p.name.clone()),
                alpaa_engine::presets::preset_entry().replace("{name}", &p.name),
            ));
        }
        out.push(Entry::Preset(
            None,
            alpaa_engine::presets::preset_save().to_string(),
        ));
        // The instructions optimized on another agent than the first.
        self.optimize_entries(&mut out);
        self.rules_entries(&mut out);
        // Each account's and agent's own settings, with or without a pick (a first agent that
        // could not be read is set up here).
        for v in &self.connectors {
            if super::instance::editable(v.config.kind) {
                // Owned: the entry keeps the connector it opens and its words.
                out.push(Entry::Instance(
                    v.config.id.clone(),
                    texts::instance_entry().replace("{name}", &v.config.name),
                ));
            }
        }
        // Who makes images, automatic or one first (`alpaa_engine::image_gen`); who writes the
        // commit messages.
        self.image_entries(&mut out);
        self.commit_entries(&mut out);
        // The switch's rotation and the project's account (`alpaa_engine::rotation`).
        let folder = self
            .current
            .as_ref()
            .and_then(|id| self.meta(id))
            .and_then(|m| m.folders.first().cloned());
        out.extend(
            alpaa_engine::rotation::offered(
                &self.switch_settings(),
                &self.projects,
                folder.as_deref(),
            )
            .into_iter()
            .map(|o| Entry::Rotation(o.gesture, o.label)),
        );
        let Some(pick) = self.pick() else {
            return out;
        };
        let Some(c) = self.connector_view(&pick.connector) else {
            return out;
        };
        let o = Offering::of(c);
        let others = ordered(&c.config.id, &o.models(), &self.order)
            .into_iter()
            .any(|m| !o.same(m, &pick.model));
        if others {
            out.extend([
                Entry::Action(super::Action::StepModel),
                Entry::Action(super::Action::StepBackModel),
            ]);
        }
        if self.has_speeds() {
            out.push(Entry::Action(super::Action::CycleSpeed));
        }
        let speeds = o.speeds(&pick.model);
        if !speeds.is_empty() {
            for sp in std::iter::once(None).chain(speeds.into_iter().map(Some)) {
                let name =
                    alpaa_engine::speed::name(sp, sp.and_then(|x| o.speed_name(&pick.model, x)));
                // Owned: the entry keeps its words and the speed it sets.
                out.push(Entry::Speed(
                    sp.map(str::to_string),
                    texts::speed_entry().replace("{speed}", name),
                ));
            }
        }
        // The agent's profiles, but the one in force: only for a conversation shown.
        let meta = self.current.as_ref().and_then(|id| self.meta(id));
        let at = meta.and_then(|m| alpaa_engine::profile::in_force(&c.config, m.profile.as_ref()));
        if let Some(at) = at {
            for p in alpaa_engine::profile::offered(&c.config) {
                if p.id != at.id {
                    // Owned: the entry keeps the profile it sets and its words.
                    out.push(Entry::Profile(
                        p.id.clone(),
                        alpaa_engine::profile::profile_entry().replace("{profile}", p.label()),
                    ));
                }
            }
        }
        for m in ordered(&c.config.id, &o.models(), &self.order) {
            if o.same(m, &pick.model) {
                continue;
            }
            out.push(Entry::Pick(
                Pick {
                    connector: c.config.id.clone(),
                    model: m.to_string(),
                    effort: None,
                    speed: None,
                },
                texts::switch_to_model().replace("{model}", &o.label(m, texts::demo())),
            ));
        }
        out
    }
}
