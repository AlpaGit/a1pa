//! The palette's entries for the model of the conversation shown: one for each model of its
//! connector ("Switch to Sonnet 5.5"), the next and previous model of that connector, each speed
//! the model runs at where it has more than one, and one effort level up or down where it takes
//! efforts; all found once words are typed (the palette opened empty stays short, and their keys
//! show on the buttons).

use alpaa_core::Pick;
use alpaa_engine::connect::Offering;
use alpaa_engine::picks::ordered;
use alpaa_ui::IconName;
use gpui::Action;

use super::entries::{Does, Entry, TaskDoes, entry};
use crate::actions::*;
use crate::model::Model;
use crate::strings as s;

fn run(icon: IconName, label: &str, shortcut: Option<&'static str>, a: impl Action) -> Entry {
    entry(icon, label.to_string(), shortcut, Does::Run(Box::new(a)))
}

/// Adds them to `entries`, every one found once words are typed.
pub(super) fn add(entries: &mut Vec<Entry>, model: &Model) {
    let start = entries.len();
    add_all(entries, model);
    add_presets(entries, model);
    add_tasks(entries, model);
    for e in &mut entries[start..] {
        e.found_only = true;
    }
}

/// Each where it does something: the next and previous model where the connector has another,
/// the effort steps where the model takes efforts, the speeds where it has more than one.
fn add_all(entries: &mut Vec<Entry>, model: &Model) {
    let pick = model
        .current
        .as_ref()
        .and_then(|id| model.meta(id))
        .and_then(|m| m.pick.clone())
        .or_else(|| model.engine.config().default_pick);
    let Some(pick) = pick else {
        return;
    };
    let Some(c) = model
        .connectors
        .iter()
        .find(|c| c.config.id == pick.connector)
    else {
        return;
    };
    let o = Offering::of(c);
    // Copied once, when the palette opens: the order and the stars of the models.
    let cfg = model.engine.config();
    let others = ordered(&c.config.id, &o.models(), &cfg)
        .into_iter()
        .any(|m| !o.same(m, &pick.model));
    if others {
        entries.extend([
            run(
                IconName::Sparkles,
                s::connector_model_next(),
                Some(crate::composer::STEP_MODEL_KEYS),
                NextModel,
            ),
            run(
                IconName::Sparkles,
                s::connector_model_previous(),
                Some(crate::composer::STEP_BACK_MODEL_KEYS),
                PreviousModel,
            ),
        ]);
    }
    if o.takes_efforts(&pick.model) {
        entries.extend([
            run(IconName::Gauge, s::effort_up(), None, EffortUp),
            run(IconName::Gauge, s::effort_down(), None, EffortDown),
        ]);
    }
    // Only where it changes something: a level or a speed the conversation chose.
    if pick.effort.is_some() || pick.speed.is_some() {
        entries.push(run(
            IconName::Undo,
            s::model_reset(),
            None,
            ResetModelOptions,
        ));
    }
    let speeds = o.speeds(&pick.model);
    if !speeds.is_empty() {
        entries.push(run(
            IconName::Zap,
            s::speed_next(),
            Some(crate::composer::SPEED_KEYS),
            CycleSpeed,
        ));
        for sp in std::iter::once(None).chain(speeds.into_iter().map(Some)) {
            let name = alpaa_engine::speed::name(sp, sp.and_then(|x| o.speed_name(&pick.model, x)));
            entries.push(entry(
                crate::composer::speed_icon(sp).unwrap_or(IconName::Zap),
                s::speed_entry().replace("{speed}", name),
                None,
                // Owned: the entry keeps the speed it sets.
                Does::Speed(sp.map(str::to_string)),
            ));
        }
    }
    // The agent's profiles, but the one in force: only for a conversation shown.
    let meta = model.current.as_ref().and_then(|id| model.meta(id));
    let at = meta.and_then(|m| alpaa_engine::profile::in_force(&c.config, m.profile.as_ref()));
    if let Some(at) = at {
        for p in alpaa_engine::profile::offered(&c.config) {
            if p.id == at.id {
                continue;
            }
            entries.push(entry(
                IconName::User,
                alpaa_engine::profile::profile_entry().replace("{profile}", p.label()),
                None,
                // Owned: the entry keeps the profile it sets.
                Does::Profile(p.id.clone()),
            ));
        }
    }
    for m in ordered(&c.config.id, &o.models(), &cfg) {
        if o.same(m, &pick.model) {
            continue;
        }
        entries.push(entry(
            IconName::Sparkles,
            s::switch_to_model().replace("{model}", &o.label(m, s::demo())),
            None,
            Does::Pick(Pick {
                // Owned: the entry keeps the pick it makes.
                connector: c.config.id.clone(),
                model: m.to_string(),
                effort: None,
                speed: None,
            }),
        ));
    }
}

/// The scheduled tasks: one made, and each one run now, paused or resumed, removed.
fn add_tasks(entries: &mut Vec<Entry>, model: &Model) {
    use alpaa_engine::schedules::said;
    entries.push(entry(
        IconName::Clock,
        // Owned: the entry keeps its label.
        said::schedule_new().to_string(),
        None,
        Does::Task(TaskDoes::New),
    ));
    for t in &model.schedules {
        let named = |text: &str| text.replace("{name}", &t.name);
        entries.push(entry(
            IconName::Clock,
            named(said::schedule_entry_edit()),
            None,
            // Owned: the entry keeps the task it opens.
            Does::Task(TaskDoes::Edit(t.id.clone())),
        ));
        if !t.text.trim().is_empty() {
            entries.push(entry(
                IconName::Play,
                named(said::schedule_entry_run()),
                None,
                // Owned: the entry keeps the task it acts on.
                Does::Task(TaskDoes::Run(t.id.clone())),
            ));
        }
        let (icon, text) = match t.paused {
            true => (IconName::Play, said::schedule_entry_resume()),
            false => (IconName::Pause, said::schedule_entry_pause()),
        };
        entries.push(entry(
            icon,
            named(text),
            None,
            // Owned: as above.
            Does::Task(TaskDoes::Pause(t.id.clone(), !t.paused)),
        ));
        entries.push(entry(
            IconName::Trash,
            named(said::schedule_entry_remove()),
            None,
            // Owned: as above.
            Does::Task(TaskDoes::Remove(t.id.clone())),
        ));
    }
}

/// The wake-ups of the conversation shown, each stopped in a line, the user's presets, each
/// applied in a line, and the choice saved as one: there even when the conversation's connector
/// is gone, when a preset helps most.
fn add_presets(entries: &mut Vec<Entry>, model: &Model) {
    // The wake-ups of the conversation shown, each paused or resumed and stopped in a line
    // (`wake`).
    if let Some(m) = model.current.as_ref().and_then(|id| model.meta(id)) {
        use alpaa_engine::wake::said;
        for w in &m.wakes {
            let (icon, words) = match w.paused {
                true => (IconName::Play, said::wake_resume_entry()),
                false => (IconName::Pause, said::wake_pause_entry()),
            };
            entries.push(entry(
                icon,
                words.replace("{name}", &w.name),
                None,
                // Owned: the entry keeps the name it pauses or resumes.
                Does::PauseWake(w.name.clone(), !w.paused),
            ));
            entries.push(entry(
                IconName::Bell,
                alpaa_engine::wake::said::wake_stop_entry().replace("{name}", &w.name),
                None,
                // Owned: the entry keeps the name it stops.
                Does::StopWake(w.name.clone()),
            ));
        }
    }
    // The background work of the conversation shown: each job's output and stop, and every one
    // stopped (`jobs`).
    if let Some(t) = model.current.as_ref().and_then(|id| model.threads.get(id)) {
        use alpaa_engine::jobs::said;
        for j in &t.jobs {
            let what = alpaa_engine::words::plain(&j.what);
            // Owned: each entry keeps the job it acts on, and its words. A subagent's work shows
            // in its thread, not as an output: only its stop.
            if j.agent.is_none() {
                entries.push(entry(
                    IconName::FileText,
                    said::entry_output().replace("{what}", &what),
                    None,
                    Does::JobOutput(j.id.clone()),
                ));
            }
            entries.push(entry(
                IconName::X,
                said::entry_stop().replace("{what}", &what),
                None,
                Does::StopJobs(Some(j.id.clone())),
            ));
        }
        if t.jobs.len() > 1 {
            entries.push(entry(
                IconName::X,
                said::entry_stop_all().to_string(),
                None,
                Does::StopJobs(None),
            ));
        }
    }
    // The project's scripts: each run or stopped, and its output shown (`scripts`).
    if let Some(Ok(listed)) = model.scripts_shown() {
        use super::entries::ScriptDoes;
        use alpaa_engine::scripts::said;
        for s in &listed.scripts {
            let running = model.script_run(&s.name).is_some_and(|r| r.state.running());
            // Owned: each entry keeps the script it acts on, and its words.
            let (icon, words, does) = match running {
                true => (
                    IconName::Stop,
                    said::stop_named(),
                    ScriptDoes::Stop(s.name.clone()),
                ),
                false => (
                    IconName::Play,
                    said::start_named(),
                    ScriptDoes::Start(s.name.clone()),
                ),
            };
            entries.push(entry(
                icon,
                words.replace("{name}", &s.name),
                None,
                Does::Script(does),
            ));
            entries.push(entry(
                IconName::FileText,
                said::output_named().replace("{name}", &s.name),
                None,
                Does::Script(ScriptDoes::Output(s.name.clone())),
            ));
        }
    }
    // The user's presets, each applied in a line, and the choice saved as one.
    // Copied: the settings, read once for these entries.
    let cfg = model.engine.config();
    for (_, p) in alpaa_engine::presets::usable(&cfg) {
        entries.push(entry(
            IconName::ListPlus,
            alpaa_engine::presets::preset_entry().replace("{name}", &p.name),
            None,
            // Owned: the entry keeps the name it applies.
            Does::Preset(p.name.clone()),
        ));
    }
    entries.push(entry(
        IconName::ListPlus,
        alpaa_engine::presets::preset_save().to_string(),
        None,
        Does::SavePreset,
    ));
}
