//! Separate permission and agent menus beside the model (docs/CONNECTORS.md §6.2,
//! docs/PYTHON.md), sharing keyboard navigation and focus restoration.
//! Its menu lists the modes the agent works in
//! (Plan, Supervised, Accept edits, Auto, Full access, from the most supervised to the freest),
//! each with a sentence, the one in force checked, then back to the settings' once one was
//! picked. A click opens the menu, never steps to the next mode. The menu takes the focus while
//! it is open (arrows, Enter, Escape; `MODE_KEYS` opens it) and gives it back. The same menu,
//! opened from the plan's line (`plan`), lists the other modes the plan may run in: a row runs
//! it there.

use std::time::{Duration, Instant};

use alpaa_core::Mode;
use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use crate::strings as s;

/// The keys that open the mode's menu ("O" for the options of the agent's freedom), as the
/// keymap binds them.
pub const MODE_KEYS: &str = "secondary-shift-o";

/// A click on the button right after a click outside closed the menu does not open it again.
const REOPEN_AFTER: Duration = Duration::from_millis(300);

mod buttons;
mod render;
mod typed;

/// The mode menu's state.
#[derive(Default)]
pub(super) struct ModeMenu {
    open: Option<Open>,
    closed_at: Option<(Instant, bool, bool)>,
}

struct Open {
    /// Menu actions stay attached to the conversation that opened them.
    id: String,
    focus: FocusHandle,
    /// The row highlighted.
    sel: usize,
    /// Where the focus goes back.
    restore: Option<FocusHandle>,
    /// The rows' scroll, when the window is too low for them all: the highlighted row shows.
    scroll: ScrollHandle,
    /// Whether the scroll has reached the mode in force since the menu opened.
    revealed: bool,
    /// Opened from the plan's line: its rows run the plan in their mode.
    run: bool,
    /// The Agent menu has tool-set and orchestration choices, never permission modes.
    agent: bool,
}

/// A row of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Mode(Mode),
    /// Back to what the settings say.
    Settings,
    /// The adversarial review flipped for the conversation (`adversarial-review`), where its
    /// agent gets a1pa's skills.
    Review,
    /// The conversation's Auto decisions flipped: its agent's questions take their recommended
    /// choice at once (the same switch as the decisions' block).
    AutoDecisions,
    Subagents,
    Python(bool),
}

/// Permission modes and their reset, or the independent tool-set and orchestration choices.
fn choices(
    modes: &[Mode],
    picked: bool,
    review: bool,
    python_only: bool,
    agent: bool,
) -> Vec<Choice> {
    if !agent {
        if python_only {
            // A real fixed permission, independently of the tool-set continuation.
            return vec![Choice::Mode(Mode::Full)];
        }
        // Owned permission rows, with the settings reset only when overridden.
        let mut out: Vec<Choice> = modes.iter().copied().map(Choice::Mode).collect();
        if picked {
            out.push(Choice::Settings);
        }
        return out;
    }
    if python_only {
        // Owned by the open menu: only the real continuation applies to this tool set.
        return vec![Choice::Python(false)];
    }
    // Owned agent rows, independent of the available permission modes: the switches first.
    let mut out = Vec::with_capacity(4);
    if review {
        out.push(Choice::Review);
    }
    out.push(Choice::AutoDecisions);
    out.push(Choice::Subagents);
    out.push(Choice::Python(true));
    out
}

impl Composer {
    /// The shown conversation's mode, when it has an effect: the mode, and whether the
    /// conversation picked it (else the settings').
    fn agent_mode(&self, cx: &App) -> Option<(Mode, bool)> {
        let model = self.model.read(cx);
        let id = self.draft_of.as_deref()?;
        if model.meta(id)?.room.is_some() {
            return None;
        }
        Some(model.mode_of(id))
    }

    /// The modes a plan of the conversation shown may run in besides its own, the most
    /// supervised first (never Plan).
    pub(super) fn plan_modes(&self, cx: &App) -> Vec<Mode> {
        let model = self.model.read(cx);
        let Some(id) = self.draft_of.as_deref() else {
            return Vec::new();
        };
        let runs_in = model.plan_runs_in(id);
        let mut modes = model.modes_offered(id);
        modes.retain(|m| *m != Mode::Plan && *m != runs_in);
        modes
    }

    /// Whether the menu is open from the plan's line.
    pub(super) fn plan_menu_open(&self) -> bool {
        self.mode_menu.open.as_ref().is_some_and(|o| o.run)
    }

    /// The plan's other modes: the menu opens, or closes.
    pub fn toggle_plan_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_mode_menu(true, false, window, cx);
    }

    /// The menu's rows for the conversation shown.
    fn mode_choices(&self, cx: &App) -> Vec<Choice> {
        if self.plan_menu_open() {
            return self.plan_modes(cx).into_iter().map(Choice::Mode).collect();
        }
        let model = self.model.read(cx);
        let Some(id) = self.draft_of.as_deref() else {
            return Vec::new();
        };
        if self.mode_menu.open.as_ref().is_some_and(|o| o.agent) {
            return choices(
                &[],
                false,
                model.review_of(id).is_some(),
                model.python_only(id),
                true,
            );
        }
        choices(
            &model.modes_offered(id),
            model.modes_apply(id) && model.mode_of(id).1,
            false,
            model.python_only(id),
            false,
        )
    }

    /// The button and its keys: the menu opens, or closes.
    pub fn toggle_mode_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Keyboard and palette gestures are independent of a preceding outside click.
        self.mode_menu.closed_at = None;
        self.open_mode_menu(false, false, window, cx);
    }

    /// Tool-set and orchestration controls have their own menu.
    pub fn toggle_agent_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mode_menu.closed_at = None;
        self.open_mode_menu(false, true, window, cx);
    }

    /// The menu opens (`run`: from the plan's line), or closes.
    fn open_mode_menu(
        &mut self,
        run: bool,
        agent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_subagents(window, cx);
        if self
            .mode_menu
            .closed_at
            .take()
            .is_some_and(|(at, was_run, was_agent)| {
                was_run == run && was_agent == agent && at.elapsed() < REOPEN_AFTER
            })
        {
            return;
        }
        // Open from the other button: it closes, and this one opens at once.
        if let Some(same) = self
            .mode_menu
            .open
            .as_ref()
            .map(|o| o.run == run && o.agent == agent)
        {
            self.close_mode_menu(window, cx);
            if same {
                return;
            }
            self.mode_menu.closed_at = None;
        }
        let Some((mode, _)) = self.agent_mode(cx) else {
            return;
        };
        // The open menu owns its target across later pane changes; a borrow would not survive.
        let Some(id) = self.draft_of.clone() else {
            return;
        };
        if !agent
            && !run
            && self.draft_of.as_deref().is_none_or(|id| {
                let model = self.model.read(cx);
                !model.modes_apply(id) && !model.python_only(id)
            })
        {
            return;
        }
        // One menu at a time above the field; the field has the keys back first.
        self.close_model_menus(window, cx);
        self.close_stash(cx);
        self.close_adds(window, cx);
        let restore = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.mode_menu.open = Some(Open {
            id,
            focus,
            sel: 0,
            restore,
            scroll: ScrollHandle::new(),
            revealed: false,
            run,
            agent,
        });
        let sel = match run {
            true => 0,
            false => self
                .mode_choices(cx)
                .iter()
                .position(|c| *c == Choice::Mode(mode))
                .unwrap_or(0),
        };
        if let Some(open) = self.mode_menu.open.as_mut() {
            open.sel = sel;
        }
        cx.notify();
    }

    pub(super) fn close_mode_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.mode_menu.open.take() else {
            return;
        };
        self.mode_menu.closed_at = Some((Instant::now(), open.run, open.agent));
        match open.restore {
            Some(f) => window.focus(&f),
            None => self.focus(window, cx),
        }
        cx.notify();
    }

    fn choose_mode(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode_menu.open.as_ref().is_none_or(|open| {
            self.model.read(cx).pane_conv(self.pane).map(String::as_str) != Some(open.id.as_str())
        }) {
            self.close_mode_menu(window, cx);
            return;
        }
        if self.plan_menu_open() {
            self.close_mode_menu(window, cx);
            if let Choice::Mode(mode) = choice {
                self.act(cx, |m, cx| m.run_plan(Some(mode), cx));
                // The line goes, its chevron with it: the focus goes back to the field.
                self.focus(window, cx);
            }
            return;
        }
        let mode = match choice {
            Choice::Mode(m) => Some(m),
            Choice::Settings => None,
            Choice::Review => {
                self.close_mode_menu(window, cx);
                self.act(cx, |m, cx| m.flip_review(cx));
                return;
            }
            Choice::AutoDecisions => {
                self.close_mode_menu(window, cx);
                if let Some(id) = self.draft_of.as_deref() {
                    let model = self.model.read(cx);
                    model
                        .engine
                        .set_auto_answers(id, Some(!model.auto_answers(id)));
                }
                return;
            }
            Choice::Subagents => {
                self.close_mode_menu(window, cx);
                self.show_subagents(window, cx);
                return;
            }
            Choice::Python(on) => {
                self.close_mode_menu(window, cx);
                self.act(cx, |m, cx| m.continue_with_python(on, cx));
                return;
            }
        };
        self.close_mode_menu(window, cx);
        self.act(cx, |m, cx| m.set_mode(mode, cx));
    }

    fn step_mode(&mut self, to: impl Fn(usize, usize) -> usize, cx: &mut Context<Self>) {
        let n = self.mode_choices(cx).len();
        self.move_mode_sel(n, to, cx);
    }

    /// The open menu's cursor moved by `to` among its `n` rows, scrolled into sight.
    fn move_mode_sel(
        &mut self,
        n: usize,
        to: impl Fn(usize, usize) -> usize,
        cx: &mut Context<Self>,
    ) {
        let header = usize::from(
            self.draft_of
                .as_deref()
                .is_some_and(|id| self.model.read(cx).python_only(id)),
        );
        if let Some(open) = self.mode_menu.open.as_mut()
            && n > 0
        {
            open.sel = to(open.sel, n).min(n - 1);
            open.scroll.scroll_to_item(open.sel + header);
            cx.notify();
        }
    }
}
