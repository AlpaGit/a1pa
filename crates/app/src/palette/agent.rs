//! The palette's entries for the coding agent of the conversation shown (docs/CONNECTORS.md §6):
//! the answers to the approval waiting first, at the top, and its modes, where the mode has an
//! effect.

use alpaa_core::Mode;
use alpaa_ui::IconName;
use gpui::Action;

use super::entries::{Does, Entry, entry};
use crate::actions::*;
use crate::model::Model;
use crate::strings as s;

fn run(icon: IconName, label: String, shortcut: Option<&'static str>, a: impl Action) -> Entry {
    entry(icon, label, shortcut, Does::Run(Box::new(a)))
}

/// Adds them to `entries`: the answers first (what the agent waits on), Smart-Compact, the
/// modes last.
pub(super) fn add(entries: &mut Vec<Entry>, model: &Model) {
    if let Some(ask) = model.asks().and_then(|a| a.first_waiting()) {
        let what = ask
            .approval
            .what
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or(&ask.approval.tool)
            .to_string();
        let said = |label: &str| {
            s::palette_setting()
                .replace("{what}", label)
                .replace("{value}", &what)
        };
        let answers = [
            run(
                IconName::Check,
                said(s::allow()),
                Some(ALLOW_KEYS),
                AllowApproval,
            ),
            run(
                IconName::Check,
                said(s::allow_turn()),
                Some(ALLOW_TURN_KEYS),
                AllowApprovalTurn,
            ),
            run(IconName::X, said(s::deny()), Some(DENY_KEYS), DenyApproval),
        ];
        entries.splice(0..0, answers);
    }
    // A plan answered in Plan mode, found by its words (the suggestions offer it first), then
    // in each other mode its agent works in.
    if let Some(id) = model.current.as_deref().filter(|id| model.plan_offered(id)) {
        // Allocated: the entry owns its label.
        let label = alpaa_engine::plus::plan_run().to_string();
        entries.insert(0, run(IconName::Play, label, None, RunPlan));
        let runs_in = model.plan_runs_in(id);
        let others = model
            .modes_offered(id)
            .into_iter()
            .filter(|m| *m != Mode::Plan && *m != runs_in);
        for (k, m) in others.enumerate() {
            // Allocated: the entry owns its label, a few per palette.
            let label = alpaa_engine::plus::plan_run_in().replace("{mode}", s::mode_label(m));
            entries.insert(
                k + 1,
                entry(IconName::Play, label, None, Does::RunPlanIn(m)),
            );
        }
    }
    decisions(entries, model);
    smart(entries, model);
    review(entries, model);
    web(entries, model);
    cutover(entries, model);
    unfinished(entries, model);
    if let Some(id) = model
        .current
        .as_deref()
        .filter(|id| model.meta(id).is_some_and(|m| m.room.is_none()))
    {
        // Owned by the palette until its command opens the separate agent menu.
        entries.push(run(
            IconName::Settings,
            s::does_agent_menu().to_owned(),
            None,
            OpenAgentMenu,
        ));
        let on = !model.python_only(id);
        // The palette owns each label and action until it closes.
        let label = alpaa_engine::python::said::action(on).to_owned();
        entries.push(if on {
            run(IconName::Settings, label, None, ContinueWithPython)
        } else {
            run(IconName::Settings, label, None, ContinueWithUsualTools)
        });
    }
    let Some(id) = model
        .current
        .as_deref()
        .filter(|id| model.modes_apply(id) || model.python_only(id))
    else {
        return;
    };
    // Owned label for the permission menu; tool-set controls live under Agent.
    entries.push(run(
        IconName::Settings,
        s::agent_mode().to_owned(),
        Some(crate::composer::MODE_KEYS),
        OpenModeMenu,
    ));
    if model.python_only(id) {
        return;
    }
    let (_, picked) = model.mode_of(id);
    let mode = |m: Mode, a: Box<dyn Action>| {
        entry(
            IconName::Settings,
            label_of(s::mode_label(m)),
            None,
            Does::Run(a),
        )
    };
    // Only the modes the conversation's agent works in.
    for m in model.modes_offered(id) {
        let action: Box<dyn Action> = match m {
            Mode::Plan => Box::new(ModePlan),
            Mode::Supervised => Box::new(ModeSupervised),
            Mode::Edits => Box::new(ModeEdits),
            Mode::Auto => Box::new(ModeAuto),
            Mode::Full => Box::new(ModeFull),
        };
        entries.push(mode(m, action));
    }
    if picked {
        entries.push(run(
            IconName::Settings,
            label_of(s::mode_as_settings_short()),
            None,
            ModeAsSettings,
        ));
    }
}

/// The agent's questions (`alpaa_engine::questions`): those of the conversation shown answered
/// or all taken as recommended, the Auto mode turned the other way, and each question another
/// conversation waits on, which opens it on its card.
fn decisions(entries: &mut Vec<Entry>, model: &Model) {
    use alpaa_engine::questions::{self, said};
    let Some(id) = model.current.as_deref() else {
        return;
    };
    let meta = model.meta(id);
    let sets = meta.map(|m| m.questions.as_slice()).unwrap_or_default();
    // "Always" on each answer that takes it: the keyboard's way to it.
    if let Some(m) = meta {
        for s in sets {
            for (k, q) in s.questions.iter().enumerate() {
                if questions::always_offered(m, q) {
                    entries.push(entry(
                        IconName::FileText,
                        said::decisions_always_entry()
                            .replace("{question}", q.question.text.trim()),
                        None,
                        Does::Always(s.n, k),
                    ));
                }
            }
        }
    }
    if questions::open(sets) > 0 {
        // Allocated: each entry owns its label, as the palette lists them.
        entries.push(run(
            IconName::MessageSquare,
            said::decisions_answer_entry().to_string(),
            Some(DECISIONS_KEYS),
            FocusDecisions,
        ));
        let recommends = sets
            .iter()
            .flat_map(|s| &s.questions)
            .any(|q| q.answer.is_none() && !q.question.recommended().is_empty());
        if recommends {
            entries.push(run(
                IconName::Check,
                said::decisions_accept_entry().to_string(),
                None,
                AcceptAllDecisions,
            ));
        }
    }
    let on = meta
        .and_then(|m| m.auto_answers)
        .unwrap_or_else(|| model.engine.auto_answers_setting());
    let flip = match on {
        true => said::decisions_auto_off(),
        false => said::decisions_auto_on(),
    };
    entries.push(run(
        IconName::Settings,
        flip.to_string(),
        None,
        AutoAnswersFlip,
    ));
    for m in model.list.iter().filter(|m| m.id != id) {
        let waiting = m
            .questions
            .iter()
            .flat_map(|s| &s.questions)
            .find(|q| q.answer.is_none() && q.question.blocks);
        let Some(q) = waiting else {
            continue;
        };
        let title = match m.title.is_empty() {
            true => s::untitled(),
            false => m.title.as_str(),
        };
        entries.push(entry(
            IconName::MessageSquare,
            said::decisions_waiting_entry()
                .replace("{question}", q.question.text.trim())
                .replace("{title}", title),
            None,
            // Owned: the entry outlives the list's borrow.
            Does::Decide(m.id.clone()),
        ));
    }
}

/// Smart-Compact for the conversation shown (docs/MEMORY.md §9 bis): turned the other way, and
/// back to the settings' once it chose.
fn smart(entries: &mut Vec<Entry>, model: &Model) {
    let Some(id) = model.current.as_deref() else {
        return;
    };
    if model.python_only(id) {
        return;
    }
    let (on, source) = model.smart_of(id);
    let chosen = source == alpaa_engine::smart::Source::Own;
    let flip = if on {
        s::smart_turn_off_here()
    } else {
        s::smart_turn_on_here()
    };
    // Allocated: each entry owns its label, as the palette lists them.
    entries.push(run(
        IconName::Settings,
        flip.to_string(),
        None,
        SmartCompactFlip,
    ));
    if chosen {
        entries.push(run(
            IconName::Settings,
            s::smart_follow_settings().to_string(),
            None,
            SmartCompactAsSettings,
        ));
    }
}

/// The adversarial review for the conversation shown, where its agent gets a1pa's skills:
/// turned the other way, and back to the settings' once it chose.
fn review(entries: &mut Vec<Entry>, model: &Model) {
    let Some((on, chosen)) = model.current.as_deref().and_then(|id| model.review_of(id)) else {
        return;
    };
    use alpaa_engine::skills::said;
    let flip = match on {
        true => said::review_turn_off_here(),
        false => said::review_turn_on_here(),
    };
    // Allocated: each entry owns its label, as the palette lists them.
    entries.push(run(IconName::Settings, flip.to_string(), None, ReviewFlip));
    if chosen {
        entries.push(run(
            IconName::Settings,
            said::review_follow().to_string(),
            None,
            ReviewAsSettings,
        ));
    }
}

/// The provider's own web search for the conversation shown, where its connector runs one:
/// turned the other way.
fn web(entries: &mut Vec<Entry>, model: &Model) {
    let Some(on) = model.current.as_deref().and_then(|id| model.web_of(id)) else {
        return;
    };
    use alpaa_engine::web_search::said;
    let flip = match on {
        true => said::web_turn_off_here(),
        false => said::web_turn_on_here(),
    };
    // Allocated: the entry owns its label, as the palette lists them.
    entries.push(run(IconName::Search, flip.to_string(), None, WebSearchFlip));
}

/// What is left to do in the folders of the conversation shown, while there is: its TEMP markers,
/// opened in the git panel.
fn unfinished(entries: &mut Vec<Entry>, model: &Model) {
    use alpaa_engine::unfinished::said;
    let n = model.unfinished_count(model.current.as_deref());
    if n == 0 {
        return;
    }
    entries.push(run(
        // Work that waits for something else: a clock, never a box already ticked.
        IconName::Clock,
        said::fill(said::title_count(), n, ""),
        None,
        crate::actions::ShowUnfinished,
    ));
}

/// What is in production for the conversation shown: its project turned the other way, and its
/// feature, which counts only in a project in production.
fn cutover(entries: &mut Vec<Entry>, model: &Model) {
    use alpaa_engine::cutover::said;
    use alpaa_engine::skills::Cutover;
    let Some(id) = model.current.as_deref() else {
        return;
    };
    // Without folders there is no project, and nothing to say of it (`cutover::of`). The first
    // project's own word is what the entry turns (`Model::flip_project_dev`).
    let p = model.production_of(Some(id));
    let Some((_, dev)) = p.projects.first() else {
        return;
    };
    let words = match dev {
        true => said::mark_prod(),
        false => said::mark_dev(),
    };
    // Allocated: each entry owns its label, as the palette lists them.
    entries.push(run(
        IconName::Settings,
        words.to_string(),
        None,
        ProjectDevFlip,
    ));
    // A mark that comes from the conversation that launched it is not this one's to turn.
    let words = match p.cut {
        Cutover::Project => return,
        _ if p.inherited => return,
        Cutover::Feature => said::mark_as_project(),
        Cutover::None => said::unreleased(),
    };
    // Allocated: each entry owns its label, as the palette lists them.
    entries.push(run(
        IconName::Settings,
        words.to_string(),
        None,
        UnreleasedFlip,
    ));
}

/// "Agent mode: Supervised".
fn label_of(value: &str) -> String {
    s::palette_setting()
        .replace("{what}", s::agent_mode())
        .replace("{value}", value)
}
