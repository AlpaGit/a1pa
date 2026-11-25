//! A provider's row. Not set up, it is quiet: its name, where it stands or what it is, and its
//! one action on the right, under the hover alone. Set up, it is a card: its name and, when
//! something needs the user, the action that repairs it, then a line per connector with its
//! usage. A row opens in place for its details, which the settings give (`details`).

use alpaa_engine::ConnectorView;
use alpaa_engine::providers::{Action, Group, Row, State, said};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, OneLine, StyledExt, TextSize, radius,
    size, space,
};
use gpui::{
    AnyElement, App, InteractiveElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::{OnAction, OnToggle, connector_line, key};
use crate::model::found::Found;
use crate::strings as s;

/// What a row is drawn from.
pub struct RowParts<'a> {
    pub row: &'a Row,
    pub views: &'a [ConnectorView],
    pub found: &'a Found,
    pub now: i64,
    /// Opened in place: its details follow its lines.
    pub open: bool,
    /// Set up while the page was open: drawn at its height of before until the page opens again,
    /// so that nothing moves under the pointer.
    pub stayed: bool,
    /// Its action is the page's main one (the welcome's first row that can be used at once).
    pub lead: bool,
}

/// The icon of an action's button: what it does, at a glance.
fn icon(action: &Action) -> Option<IconName> {
    match action {
        Action::Install(_) | Action::InstallAgent(_) => Some(IconName::Download),
        Action::SignIn(_) | Action::Reconnect(_) | Action::Apart(_) => Some(IconName::LogIn),
        Action::NewKey(_) => Some(IconName::Key),
        Action::Update(_) => Some(IconName::RefreshCw),
        _ => None,
    }
}

/// A row: quiet when its provider is not set up, a card once it is; `details` under it when it
/// is open. `on_toggle` opens and closes it (None: it does not open).
pub fn draw_row(
    parts: RowParts<'_>,
    on_action: &OnAction,
    on_toggle: Option<&OnToggle>,
    details: Option<AnyElement>,
    cx: &App,
) -> Stateful<gpui::Div> {
    let theme = cx.theme();
    let row = parts.row;
    // The row's stable name; each element id below is built from it for the frame (a short
    // string per button, which GPUI keeps as the element's id).
    let k = key(&row.id);
    let set_up = row.set_up();
    // The row's name for its hover, which shows a quiet row's action.
    let group = SharedString::from(format!("{k}-row"));
    // The action's button, the row's one primary action: raised where it repairs a provider
    // set up or uses what the machine holds (a CLI found, a server that answers), quiet where
    // it only opens the row or adds a provider like any other.
    let action = row
        .action
        .as_ref()
        // Opened, a row that only opens has nothing more to offer in its title, and an account
        // to sign in apart has its button beside it in the card (one per context).
        .filter(|a| !(parts.open && matches!(a, Action::Open | Action::Apart(_))))
        .zip(said::row_action(row))
        .map(|(a, label)| {
            let icon = icon(a);
            let quiet = !set_up && matches!(a, Action::Open | Action::AddAgent(_));
            // A login apart under way keeps its button's place, at work and taking no click.
            let busy = alpaa_engine::providers::signed::under_way(a, parts.views);
            let label = if busy { said::signing_in_now() } else { label };
            // Shared: the button's handler keeps the page's runner; the action is copied into it.
            let (run, a) = (OnAction::clone(on_action), a.clone());
            // A row that only opens opens as its title does (its id copied for the handler).
            let toggle = on_toggle.map(|t| (OnToggle::clone(t), row.id.clone()));
            let button = Button::new(SharedString::from(format!("{k}-action")), label)
                .variant(if quiet {
                    ButtonVariant::Ghost
                } else if parts.lead {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .small()
                .busy(busy)
                // A list of quiet rows shows one action at a time: the hovered row's.
                .when(quiet, |b| b.reveal_on_hover(group.clone()))
                .on_click(move |_, window, cx| {
                    // Its own click: the row under it does not open for it too.
                    cx.stop_propagation();
                    match (&a, &toggle) {
                        (Action::Open, Some((toggle, id))) => toggle(id, window, cx),
                        _ => run(&a, window, cx),
                    }
                });
            match icon {
                Some(i) => button.icon(i),
                None => button,
            }
        });
    // An install under way keeps its button's place, at work and taking no click: nothing
    // moves while it runs, nor when it ends.
    let action = action.or_else(|| {
        (row.state == State::Installing).then(|| {
            Button::new(
                SharedString::from(format!("{k}-action")),
                said::installing_now(),
            )
            .variant(ButtonVariant::Secondary)
            .small()
            .icon(IconName::Download)
            .busy(true)
        })
    });
    // Anthropic and OpenAI not set up: their key is one opening away, beside the account's
    // action.
    let key_button = (!set_up && row.group == Group::Main && !parts.open)
        .then_some(on_toggle)
        .flatten()
        .map(|toggle| {
            // Shared and copied: the handler keeps the page's toggle and the row's id.
            let (toggle, id) = (OnToggle::clone(toggle), row.id.clone());
            Button::new(SharedString::from(format!("{k}-key")), s::api_key_short())
                .ghost()
                .small()
                .icon(IconName::Key)
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    toggle(&id, window, cx)
                })
        });
    let chevron = on_toggle.filter(|_| set_up || parts.open).map(|toggle| {
        // Shared and copied: the handler keeps the page's toggle and the row's id.
        let (toggle, id) = (OnToggle::clone(toggle), row.id.clone());
        let (icon, label) = if parts.open {
            (IconName::ChevronUp, s::provider_less())
        } else {
            (IconName::ChevronDown, s::provider_more())
        };
        IconButton::new(SharedString::from(format!("{k}-open")), icon, label).on_click(
            move |_, window, cx| {
                cx.stop_propagation();
                toggle(&id, window, cx)
            },
        )
    });
    // A shared string for the element: the name is static, or the user's copied once.
    let name = SharedString::from(said::name(row));
    // Owned for the lines below: they leave out a connector named like its row.
    let row_name = name.to_string();
    // A row set up during this visit says where it stands in its hint, on its one line: a line
    // more under its title would move every row below (`RowParts::stayed`).
    let stayed_line = parts.stayed && !parts.open;
    let hint = if !set_up {
        Some(said::hint(row))
    } else if stayed_line {
        row.connectors
            .first()
            .and_then(|&i| parts.views.get(i))
            .map(|v| {
                let signing_in = parts.found.signs_in(&v.config.id);
                // An agent being read or fetched says it by its listing.
                let standing = said::standing(v, signing_in);
                std::borrow::Cow::Owned(match standing.is_empty() {
                    true => v
                        .listing
                        .as_ref()
                        .and_then(|l| l.said())
                        .unwrap_or_default(),
                    false => standing,
                })
            })
    } else {
        None
    };
    // The title line: clicking it opens the row, as its chevron does.
    let title = div()
        .id(SharedString::from(format!("{k}-title")))
        .min_h(size::CONTROL_MD)
        .flex()
        .items_center()
        .gap(space::S3)
        .child(super::mark(&row.id))
        .child(
            div()
                .flex_shrink_0()
                .text_scale(TextSize::Md)
                .text_color(theme.text)
                .child(name),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .children(hint.map(OneLine::new)),
        )
        // The key last: the same width on each row, it lines the rows' buttons up at the right,
        // whatever the action's word.
        .children(action)
        .children(key_button)
        .children(chevron)
        .when_some(on_toggle, |d, toggle| {
            // Shared and copied: the handler keeps the page's toggle and the row's id.
            let (toggle, id) = (OnToggle::clone(toggle), row.id.clone());
            d.cursor_pointer()
                .on_click(move |_, window, cx| toggle(&id, window, cx))
        });
    // Opened, the details draw the connectors, each with its own tools.
    let lines: Vec<gpui::Div> = match details {
        Some(_) => Vec::new(),
        None if stayed_line => Vec::new(),
        None => row
            .connectors
            .iter()
            .filter_map(|&i| parts.views.get(i))
            .filter_map(|v| {
                let signing_in = parts.found.signs_in(&v.config.id);
                connector_line(v, parts.views, &row_name, parts.now, signing_in, cx)
            })
            .collect(),
    };
    let card = (set_up && !parts.stayed) || parts.open;
    div()
        .id(group.clone())
        .group(group)
        .flex()
        .flex_col()
        .gap(space::S2)
        .px(space::S4)
        .py(if card { space::S3 } else { space::S1 })
        .rounded(radius::MD)
        .when(card, |d| d.bg(theme.bg_surface))
        .when(!card, |d| d.hover(|s| s.bg(theme.bg_hover)))
        .child(title)
        .children(lines)
        .children(details)
}
