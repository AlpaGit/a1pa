//! The model's choices and the coding agent's actions, as the keymap and the palette run them:
//! the effort, the model and the speed of the conversation shown, its agent's mode, its
//! switches, and its approvals' answers (docs/CONNECTORS.md §6).

use alpaa_core::{Decision, Mode};
use gpui::{Context, Div, InteractiveElement, Stateful};

use crate::actions::*;
use crate::workspace::Workspace;

impl Workspace {
    /// The effort, the model and the speed of the conversation shown, as its composer steps
    /// them; a step with nothing to step to says so.
    pub(super) fn bind_model(&self, root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(cx.listener(|this, _: &CycleEffort, _, cx| {
            if !this.composer.update(cx, |c, cx| c.cycle_effort(cx)) {
                this.notify(alpaa_engine::effort::effort_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &NextRecentModel, _, cx| {
            if !this.composer.update(cx, |c, cx| c.cycle_model(false, cx)) {
                this.notify(crate::strings::recent_models_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &PreviousRecentModel, _, cx| {
            if !this.composer.update(cx, |c, cx| c.cycle_model(true, cx)) {
                this.notify(crate::strings::recent_models_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &NextModel, _, cx| {
            if !this.composer.update(cx, |c, cx| c.step_model(false, cx)) {
                this.notify(crate::strings::connector_models_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &PreviousModel, _, cx| {
            if !this.composer.update(cx, |c, cx| c.step_model(true, cx)) {
                this.notify(crate::strings::connector_models_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &ResetModelOptions, _, cx| {
            this.composer.update(cx, |c, cx| c.reset_options(cx));
        }))
        .on_action(cx.listener(|this, _: &CycleSpeed, _, cx| {
            if !this.composer.update(cx, |c, cx| c.cycle_speed(cx)) {
                this.notify(crate::strings::speed_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &EffortUp, _, cx| {
            let takes = this.composer.read(cx).takes_efforts(cx);
            if !this.composer.update(cx, |c, cx| c.step_effort(true, cx)) && !takes {
                this.notify(alpaa_engine::effort::effort_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &EffortDown, _, cx| {
            let takes = this.composer.read(cx).takes_efforts(cx);
            if !this.composer.update(cx, |c, cx| c.step_effort(false, cx)) && !takes {
                this.notify(alpaa_engine::effort::effort_none(), None, cx);
            }
        }))
    }

    /// The coding agent's mode for the conversation shown, and its approvals' answers
    /// (docs/CONNECTORS.md §6).
    pub(super) fn bind_agent(&self, root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(
            cx.listener(|this, _: &ModePlan, _, cx| this.agent_mode(Some(Mode::Plan), cx)),
        )
        .on_action(cx.listener(|this, _: &ModeSupervised, _, cx| {
            this.agent_mode(Some(Mode::Supervised), cx)
        }))
        .on_action(cx.listener(|this, _: &ModeEdits, _, cx| this.agent_mode(Some(Mode::Edits), cx)))
        .on_action(cx.listener(|this, _: &ModeAuto, _, cx| this.agent_mode(Some(Mode::Auto), cx)))
        .on_action(cx.listener(|this, _: &ModeFull, _, cx| this.agent_mode(Some(Mode::Full), cx)))
        .on_action(cx.listener(|this, _: &RunPlan, _, cx| {
            this.model.update(cx, |m, cx| m.run_plan(None, cx))
        }))
        .on_action(cx.listener(|this, _: &WorkInCopy, _, cx| {
            this.model
                .update(cx, |m, cx| m.work_in_copy(Default::default(), cx))
        }))
        .on_action(cx.listener(|this, _: &PrepareCopy, _, cx| {
            this.model.update(cx, |m, cx| m.prepare_copy(cx))
        }))
        .on_action(cx.listener(|this, _: &ModeAsSettings, _, cx| this.agent_mode(None, cx)))
        .on_action(cx.listener(|this, _: &SmartCompactFlip, _, cx| {
            this.model.update(cx, |m, cx| m.flip_smart(cx))
        }))
        .on_action(cx.listener(|this, _: &SmartCompactAsSettings, _, cx| {
            this.model.update(cx, |m, cx| m.set_compact(None, cx))
        }))
        .on_action(cx.listener(|this, _: &ReviewFlip, _, cx| {
            this.model.update(cx, |m, cx| m.flip_review(cx))
        }))
        .on_action(cx.listener(|this, _: &ReviewAsSettings, _, cx| {
            this.model.update(cx, |m, cx| m.set_review(None, cx))
        }))
        .on_action(cx.listener(|this, _: &WebSearchFlip, _, cx| {
            this.model.update(cx, |m, cx| m.flip_web(cx))
        }))
        .on_action(cx.listener(|this, _: &ProjectDevFlip, _, cx| {
            this.model.update(cx, |m, cx| m.flip_project_dev(cx))
        }))
        .on_action(cx.listener(|this, _: &UnreleasedFlip, _, cx| {
            this.model.update(cx, |m, cx| m.flip_unreleased(cx))
        }))
        .on_action(cx.listener(|this, _: &ShowUnfinished, window, cx| {
            this.set_git(true, cx);
            // The panel on a folder that has markers: the one shown, else the first that has.
            let other = {
                let m = this.model.read(cx);
                let has = |f: &std::path::PathBuf| m.unfinished_in(f).is_some();
                match m.folder().filter(has) {
                    Some(_) => None,
                    None => m.folders().into_iter().find(has),
                }
            };
            if let Some(folder) = other {
                this.model.update(cx, |m, cx| m.focus_folder(folder, cx));
            }
            this.git.update(cx, |g, cx| g.show_unfinished(window, cx));
        }))
        .on_action(
            cx.listener(|this, _: &AllowApproval, _, cx| this.answer_first(Decision::Allow, cx)),
        )
        .on_action(cx.listener(|this, _: &AllowApprovalTurn, _, cx| {
            this.answer_first(Decision::AllowTurn, cx)
        }))
        .on_action(
            cx.listener(|this, _: &DenyApproval, _, cx| this.answer_first(Decision::Deny, cx)),
        )
    }

    fn agent_mode(&mut self, mode: Option<Mode>, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.set_mode(mode, cx));
    }

    fn answer_first(&mut self, decision: Decision, cx: &mut Context<Self>) {
        self.model.update(cx, |m, _| {
            m.answer_first(decision);
        });
    }
}
