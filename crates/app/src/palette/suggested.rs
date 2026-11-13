//! The palette opened empty offers first a few actions the moment makes likely
//! (`alpaa_engine::suggest`): each is the list's own entry when it has one, else one made for
//! the moment (stopping, answering an approval), which the full list and the filter leave out.

use alpaa_engine::setting_list::Setting;
use alpaa_engine::suggest::{Moment, Suggestion, suggest};
use alpaa_ui::IconName;
use gpui::{Action, App, Entity};

use super::entries::{Does, Entry, entry};
use crate::actions::*;
use crate::model::Model;
use crate::strings as s;
use alpaa_engine::TurnState;

/// The moment, as the conversation shown says it.
fn moment(model: &Model) -> Moment {
    let thread = model.thread();
    let limited = matches!(
        thread.and_then(|t| t.turn.as_ref()),
        Some(TurnState::Waiting { limit: true, .. })
    );
    let current = model.current.as_deref();
    Moment {
        connectors: !model.connectors.is_empty(),
        running: thread.is_some_and(|t| t.running()),
        limited,
        resettable: limited && crate::thread::resettable(model).is_some(),
        asking: model.asking(),
        decisions: current
            .and_then(|id| model.meta(id))
            .is_some_and(|m| alpaa_engine::questions::open(&m.questions) > 0),
        folders: current
            .and_then(|id| model.meta(id))
            .is_some_and(|m| !m.folders.is_empty()),
        recent: current.is_some_and(|id| changed_lately(model, id)),
        big_instructions: model
            .instructions()
            .is_some_and(|i| alpaa_engine::optimize::said::offer(i, "").is_some()),
        rules: model.instructions().is_some_and(|i| !i.rules.is_empty()),
        plan: current.is_some_and(|id| model.plan_offered(id)),
    }
}

/// Messages since a change of model within which going back to the model before is offered.
const LATELY: u64 = 2;

/// The conversation changed model within its last messages, to one it can go back from.
fn changed_lately(model: &Model, id: &str) -> bool {
    let count = model.thread().and_then(|t| t.count).unwrap_or(0);
    let last = model.meta(id).and_then(|m| m.marks.last().map(|m| m.at));
    last.is_some_and(|at| at + LATELY >= count) && model.engine.recent_models(id).len() > 1
}

/// What a suggestion does, and how an entry made for it reads when the list has none.
fn does(s: Suggestion) -> (Does, IconName, &'static str, Option<&'static str>) {
    let run = |a: Box<dyn Action>| Does::Run(a);
    match s {
        Suggestion::AddConnector => (
            Does::Reveal(Setting::Connectors),
            IconName::Plus,
            s::add_connector(),
            None,
        ),
        Suggestion::UseReset => (
            run(Box::new(UseReset)),
            IconName::RefreshCw,
            alpaa_engine::usage::said::use_reset(),
            None,
        ),
        Suggestion::PickModel => (
            run(Box::new(ModelPicker)),
            IconName::Sparkles,
            s::pick_model(),
            Some("secondary-/"),
        ),
        Suggestion::Usage => (
            run(Box::new(OpenUsage)),
            IconName::Gauge,
            alpaa_engine::usage::said::title(),
            Some("secondary-shift-u"),
        ),
        Suggestion::Stop => (
            run(Box::new(StopReply)),
            IconName::Square,
            s::stop(),
            Some("escape"),
        ),
        Suggestion::AllowApproval => (
            run(Box::new(AllowApproval)),
            IconName::Check,
            s::allow(),
            Some(ALLOW_KEYS),
        ),
        Suggestion::Decisions => (
            run(Box::new(FocusDecisions)),
            IconName::MessageSquare,
            alpaa_engine::questions::said::decisions_answer_entry(),
            Some(DECISIONS_KEYS),
        ),
        Suggestion::Git => (
            run(Box::new(ToggleGit)),
            IconName::GitBranch,
            s::git(),
            Some("secondary-shift-g"),
        ),
        Suggestion::CommitMessage => (
            run(Box::new(WriteCommitMessage)),
            IconName::Sparkles,
            s::git_write_palette(),
            Some(crate::git_panel::WRITE_MESSAGE_KEYS),
        ),
        Suggestion::PreviousModel => (
            run(Box::new(NextRecentModel)),
            IconName::Sparkles,
            s::recent_model_next(),
            Some(crate::composer::NEXT_MODEL_KEYS),
        ),
        // The list's own entry (its agent, what the files weigh) when it has one.
        Suggestion::Optimize => (
            Does::Optimize(None),
            IconName::FileText,
            alpaa_engine::optimize::said::optimize(),
            None,
        ),
        // The list's own entry: every rule at once, or the one.
        Suggestion::AddRules => (Does::AddRules(Vec::new()), IconName::FileText, "", None),
        Suggestion::RunPlan => (
            run(Box::new(RunPlan)),
            IconName::Play,
            alpaa_engine::plus::plan_run(),
            None,
        ),
    }
}

/// Whether two entries do the same.
fn same(a: &Does, b: &Does) -> bool {
    match (a, b) {
        (Does::Run(x), Does::Run(y)) => x.partial_eq(y.as_ref()),
        (Does::Reveal(x), Does::Reveal(y)) => x == y,
        // The suggestion stands for the list's first entry, on the agent offered first.
        (Does::Optimize(_), Does::Optimize(None)) => true,
        // The suggestion stands for the list's first entry of the rules: all of them, or the one.
        (Does::AddRules(rules), Does::AddRules(_)) => !rules.is_empty(),
        _ => false,
    }
}

/// The entries to offer first, as indexes in `entries`; those the list lacks are added at its
/// end (from `entries.len()` as it was given: the full list stops there).
pub(super) fn suggested(entries: &mut Vec<Entry>, model: &Entity<Model>, cx: &App) -> Vec<usize> {
    let picks = suggest(&moment(model.read(cx)));
    let listed = entries.len();
    picks
        .into_iter()
        .map(|pick| {
            let (what, icon, label, keys) = does(pick);
            match entries[..listed].iter().position(|e| same(&e.does, &what)) {
                Some(k) => k,
                None => {
                    entries.push(entry(icon, label.to_string(), keys, what));
                    entries.len() - 1
                }
            }
        })
        .collect()
}
