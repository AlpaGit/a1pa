//! A failure in the thread: what went wrong, said in the user's words, with the one action that
//! repairs it (sign in again, change model, open the settings), and when a limit lifts.

use alpaa_engine::FailureKind;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Icon, IconName, IconSize, StyledExt, TextSize, radius,
    space,
};
use gpui::{
    Context, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder,
};

use super::ThreadView;
use crate::strings as s;

impl ThreadView {
    pub(super) fn render_failure(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = cx.theme().clone();
        let Some(failure) = self
            .model
            .read(cx)
            .thread_of(self.id.as_deref())
            .and_then(|t| t.failure.clone())
        else {
            return div().into_any_element();
        };
        let connectors = self.model.read(cx).connectors.len();
        let no_connector = connectors == 0;
        let other = (connectors > 1).then_some((s::use_other_account(), 1));
        let now = chrono::Utc::now().timestamp_millis();
        let held = match failure.kind {
            FailureKind::Limit => limit_held(
                self.model.read(cx),
                self.id.as_deref(),
                failure.connector.as_deref(),
                now,
            ),
            _ => Held::Nothing,
        };
        // A ChatGPT account with banked resets at its limit: spending one is the action.
        let reset = match (&failure.kind, &held) {
            (FailureKind::Limit, Held::Account) => resettable(
                self.model.read(cx),
                self.id.as_deref(),
                failure.connector.as_deref(),
            ),
            _ => None,
        };
        let (text, action): (&str, Option<(&str, u8)>) = match failure.kind {
            FailureKind::Auth => (s::failure_auth(), Some((s::reconnect(), 0))),
            FailureKind::Limit => match held {
                Held::Account if reset.is_some() => (
                    s::failure_limit(),
                    Some((alpaa_engine::usage::said::use_reset(), 4)),
                ),
                Held::Account => (s::failure_limit(), other),
                // Only this model is at its limit: another model of the account answers now.
                Held::Model(_) => (s::failure_model_limit(), Some((s::pick_model(), 1))),
                // Over since (its reset, an answer): what was stopped can go again.
                Held::Nothing => (s::failure_limit_over(), None),
            },
            FailureKind::Credit => (s::failure_credit(), Some((s::pick_model(), 1))),
            FailureKind::Down => (s::failure_down(), None),
            FailureKind::Unknown => (s::failure_unknown(), None),
            FailureKind::Cut => (s::failure_cut(), None),
            FailureKind::Refused => (s::failure_refused(), Some((s::pick_model(), 1))),
            FailureKind::NoConnector if no_connector => {
                (s::failure_no_connector(), Some((s::add_connector(), 2)))
            }
            FailureKind::NoConnector => (s::failure_no_connector(), Some((s::pick_model(), 1))),
            FailureKind::Disk => (s::failure_disk(), None),
            FailureKind::Unreadable => (s::failure_unreadable(), None),
            // Another model when there is one; else the settings, where its command is fixed.
            FailureKind::Missing if connectors > 1 => {
                (s::failure_missing(), Some((s::pick_model(), 1)))
            }
            FailureKind::Missing => (s::failure_missing(), Some((s::settings(), 2))),
        };
        // A folder of the conversation that cannot be opened, its wait stopped: named, its folder
        // menu the action (another folder, or none). a1pa's own sentence: no words under it.
        // Allocated: that sentence with its folder, when the row is drawn; the others are static.
        let named = failure.folder.is_some();
        let (text, action): (SharedString, _) = match failure.folder.as_deref() {
            Some(folder) => (
                alpaa_engine::waiting::folder_gone_line(folder).into(),
                Some((s::wait_change_folder(), 5)),
            ),
            None => (text.into(), action),
        };
        // The connector's CLI at a version a1pa cannot work with: said on the turn it failed,
        // its update the action (copied out of the model: a few words).
        let cli = failure.connector.as_ref().and_then(|id| {
            let model = self.model.read(cx);
            model
                .connectors
                .iter()
                .find(|c| &c.config.id == id)
                .and_then(|c| c.cli.clone())
        });
        // Its update is the action, busy in place while it runs: nothing moves under the cursor.
        let updating = cli
            .as_ref()
            .is_some_and(|v| v.state == alpaa_engine::clis::CliState::Updating);
        let action = match &cli {
            Some(v) if v.update.is_some() && updating => Some((s::cli_updating(), 3)),
            Some(v) if v.update.is_some() => Some((s::cli_update(), 3)),
            _ => action,
        };
        // Signed out with other connectors: signing in again is the action, another account the
        // quiet one beside it (docs/CONNECTORS.md §5.3), its picker grouped by connector.
        let signs_in = failure.connector.as_ref().is_some_and(|id| {
            self.model
                .read(cx)
                .connectors
                .iter()
                .any(|c| &c.config.id == id && c.config.kind.signs_in())
        });
        let second = ((failure.kind == FailureKind::Auth && signs_in && cli.is_none())
            || reset.is_some())
        .then_some(())
        .filter(|_| connectors > 1)
        .map(|_| s::use_other_account());
        // The provider's own words come along, as they are (AGENTS.md §3: transmitted, never
        // replaced), only without the banned middle dot (§4).
        let words = match named {
            true => String::new(),
            false => s::clean(failure.text.trim()),
        };
        // Its buttons are kept clear of the notice (`crate::clear`).
        let acts = action.is_some() || second.is_some();
        div()
            .relative()
            .flex()
            .items_center()
            .gap(space::S3)
            .px(space::S4)
            .py(space::S3)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            .when(acts, |d| d.child(crate::clear::keep_clear(false)))
            .child(
                Icon::new(IconName::AlertCircle)
                    .size(IconSize::Md)
                    .color(theme.danger),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        div()
                            .text_scale(TextSize::Md)
                            .text_color(theme.text)
                            .child(text),
                    )
                    .when(!words.is_empty(), |d| {
                        d.child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_muted)
                                .child(words),
                        )
                    })
                    .when_some(cli, |d, cli| {
                        d.child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text)
                                .child(alpaa_engine::clis::said(&cli)),
                        )
                    }),
            )
            .when_some(second, |d, label| {
                d.child(
                    Button::new("failure-other", label)
                        .variant(ButtonVariant::Ghost)
                        .small()
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(f) = &this.on_pick_model {
                                f(window, cx);
                            }
                        })),
                )
            })
            .when_some(action, |d, (label, which)| {
                let connector = failure.connector.clone();
                // Owned: the click keeps the account it spends a reset of.
                let reset = reset.clone();
                d.child(
                    Button::new("failure-action", label)
                        .variant(ButtonVariant::Secondary)
                        .small()
                        .busy(which == 3 && updating)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if which == 5 {
                                // Boxed: GPUI dispatches an action as a trait object.
                                window
                                    .dispatch_action(Box::new(crate::actions::OpenFolderMenu), cx);
                                return;
                            }
                            if which == 4 {
                                if let (Some(f), Some(id)) = (&this.on_reset, &reset) {
                                    f(id.clone(), window, cx);
                                }
                                return;
                            }
                            if which == 3 {
                                if let Some(id) = &connector {
                                    this.model.read(cx).engine.update_cli(id);
                                }
                                return;
                            }
                            if which == 0 {
                                // One click: the failing account's own login, and the queue resumes.
                                let model = this.model.read(cx);
                                let account = connector.as_ref().and_then(|id| {
                                    model.connectors.iter().find(|c| &c.config.id == id)
                                });
                                if let Some(c) = account.filter(|c| c.config.kind.signs_in()) {
                                    crate::connect::login(c.config.clone(), model.engine.clone());
                                    return;
                                }
                            }
                            let f = if which == 1 {
                                &this.on_pick_model
                            } else {
                                &this.on_settings
                            };
                            if let Some(f) = f {
                                f(window, cx);
                            }
                        })),
                )
            })
            .into_any_element()
    }
}

/// What a usage limit holds now of the conversation shown, on `connector` (its pick's when
/// None).
pub(super) enum Held {
    /// Every model of that account.
    Account,
    /// Only the model the conversation runs on, by its name: the account's others answer.
    Model(String),
    Nothing,
}

/// The account a limit holds the conversation shown on (`connector`, else its pick's), when it
/// is a ChatGPT account with banked resets: what "Use a reset" spends one of.
pub(super) fn resettable(
    model: &crate::model::Model,
    conv: Option<&str>,
    connector: Option<&str>,
) -> Option<String> {
    let pick = conv
        .and_then(|id| model.meta(id))
        .and_then(|m| m.pick.as_ref());
    let id = connector.or(pick.map(|p| p.connector.as_str()))?;
    model
        .connectors
        .iter()
        .find(|c| {
            c.config.id == id
                && c.config.kind == alpaa_engine::config::ConnectorKind::ChatgptAccount
                && c.usage.resets.is_some_and(|n| n > 0)
        })
        // Owned: the button keeps the account it spends a reset of.
        .map(|c| c.config.id.clone())
}

pub(super) fn limit_held(
    model: &crate::model::Model,
    conv: Option<&str>,
    connector: Option<&str>,
    now: i64,
) -> Held {
    let pick = conv
        .and_then(|id| model.meta(id))
        .and_then(|m| m.pick.clone());
    let Some(id) = connector.or(pick.as_ref().map(|p| p.connector.as_str())) else {
        return Held::Nothing;
    };
    let Some(c) = model.connectors.iter().find(|c| c.config.id == id) else {
        return Held::Nothing;
    };
    if c.limited.is_some_and(|at| at > now) {
        return Held::Account;
    }
    match pick {
        Some(p) if p.connector == id && c.limited_for(&p.model).is_some_and(|at| at > now) => {
            Held::Model(crate::connect::model_label(&p.model))
        }
        _ => Held::Nothing,
    }
}
