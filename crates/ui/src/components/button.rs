//! Buttons with a text label.
//!
//! Like native desktop buttons, they do not take focus when clicked (the composer keeps it); they
//! are reached with Tab and pressed with Enter or Space, and show a ring only when focused from
//! the keyboard.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, Corner, ElementId, FocusHandle, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseButton, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement,
    Styled, Window, anchored, deferred, div, prelude::FluentBuilder, svg,
};

use crate::components::icon_button::held_off;
use crate::components::kbd::Kbd;
use crate::components::one_line::OneLine;
use crate::components::tooltip::{Tooltip, bubble};
use crate::focus::{focus_ring, focus_visible, note_pointer};
use crate::hints::shortcut_hints;
use crate::icon::IconName;
use crate::theme::{ActiveTheme, StyledExt, TextSize, Theme, opacity, radius, size, space};

pub(crate) type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// How much faster a button's detail shrinks than its label in a tight row: it is all but gone
/// before the label is cut.
const DETAIL_SHRINK: f32 = 50.;

/// Visual weight. One primary per context (AGENTS.md §3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonVariant {
    /// The main action: accent fill.
    Primary,
    /// A secondary action: subtle neutral fill.
    #[default]
    Secondary,
    /// A quiet action: no fill until hovered.
    Ghost,
    /// An inline action in accent text, like "Undo" in a toast.
    Link,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonSize {
    /// 28 px high.
    Sm,
    /// 32 px high.
    #[default]
    Md,
}

impl ButtonSize {
    pub(crate) fn height(self) -> gpui::Pixels {
        match self {
            ButtonSize::Sm => size::CONTROL_SM,
            ButtonSize::Md => size::CONTROL_MD,
        }
    }
}

/// Colors of a variant in each state.
pub(crate) struct Palette {
    pub bg: Option<Hsla>,
    pub hover_bg: Hsla,
    pub pressed_bg: Hsla,
    pub fg: Hsla,
    pub hover_fg: Hsla,
}

pub(crate) fn palette(variant: ButtonVariant, theme: &Theme) -> Palette {
    match variant {
        ButtonVariant::Primary => Palette {
            bg: Some(theme.accent),
            hover_bg: theme.accent_hover,
            pressed_bg: theme.accent,
            fg: theme.text_on_accent,
            hover_fg: theme.text_on_accent,
        },
        ButtonVariant::Secondary => Palette {
            bg: Some(theme.bg_active),
            hover_bg: theme.bg_pressed,
            pressed_bg: theme.bg_active,
            fg: theme.text,
            hover_fg: theme.text,
        },
        ButtonVariant::Ghost => Palette {
            bg: None,
            hover_bg: theme.bg_hover,
            pressed_bg: theme.bg_active,
            fg: theme.text_muted,
            hover_fg: theme.text,
        },
        ButtonVariant::Link => Palette {
            bg: None,
            hover_bg: theme.bg_hover,
            pressed_bg: theme.bg_active,
            fg: theme.accent,
            hover_fg: theme.accent,
        },
    }
}

/// The focus handle of a stateless control, kept across frames under its element id.
pub(crate) fn control_focus(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window
        .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle().tab_stop(true))
        .read(cx)
        .clone()
}

/// Group name used to restyle a control's children while it is hovered.
pub(crate) const CONTROL_GROUP: &str = "alpaa-ui-control";

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    variant: ButtonVariant,
    size: ButtonSize,
    icon: Option<IconName>,
    disabled: bool,
    /// At work: it says what it does and takes no click, drawn at full strength (its words are
    /// what the user reads then, not a refusal).
    busy: bool,
    full_width: bool,
    tooltip: Option<SharedString>,
    /// Its keys, in the tooltip and under it while Cmd/Ctrl is held.
    shortcut: Option<SharedString>,
    /// What more the label says, after it, in a quieter color (the model's effort).
    detail: Option<SharedString>,
    /// A quiet icon after the label and its detail (the model's speed).
    trail: Option<IconName>,
    /// It opens a menu (Some), open now (true): a quiet chevron at its end.
    menu: Option<bool>,
    /// Shown only under its group's hover, or with the keyboard's focus (`reveal_on_hover`).
    reveal_group: Option<SharedString>,
    /// Its shortcut hint shows below it, ending where it ends (hint_end).
    hint_end: bool,
    /// Its label fainter at rest than its variant's (`faint`).
    faint: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            icon: None,
            disabled: false,
            busy: false,
            full_width: false,
            tooltip: None,
            shortcut: None,
            detail: None,
            trail: None,
            menu: None,
            reveal_group: None,
            hint_end: false,
            faint: false,
            on_click: None,
        }
    }

    /// Its label fainter at rest than its variant's, as its hover shows it: a value that says
    /// there is none ("None" keys), told apart from the values beside it.
    pub fn faint(mut self, faint: bool) -> Self {
        self.faint = faint;
        self
    }

    /// Its shortcut hint (Cmd/Ctrl held) shows below it, its right edge on the button's: for a
    /// wide button with a small one on its left, whose wider hint would run under this one's.
    pub fn hint_end(mut self, end: bool) -> Self {
        self.hint_end = end;
        self
    }

    /// It opens a menu, `open` now: a quiet chevron at its end, and its hover color while the
    /// menu is open.
    pub fn menu(mut self, open: bool) -> Self {
        self.menu = Some(open);
        self
    }

    /// What more the label says, after it in a quieter color; it is cut before the label is.
    pub fn detail(mut self, detail: Option<impl Into<SharedString>>) -> Self {
        self.detail = detail.map(Into::into);
        self
    }

    /// A quiet icon at the end, after the label and its detail.
    pub fn trail(mut self, icon: Option<IconName>) -> Self {
        self.trail = icon;
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn primary(self) -> Self {
        self.variant(ButtonVariant::Primary)
    }

    pub fn ghost(self) -> Self {
        self.variant(ButtonVariant::Ghost)
    }

    pub fn link(self) -> Self {
        self.variant(ButtonVariant::Link)
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn small(self) -> Self {
        self.size(ButtonSize::Sm)
    }

    /// An icon before the label.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// At work (a commit, a push): no click, no dimming.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }

    /// What it does, on hover; on a disabled button, why it can't (shown on keyboard focus too:
    /// a disabled button that says why stays a tab stop).
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Its keys (as the keymap writes them): beside the tooltip, and under the button while
    /// Cmd/Ctrl is held, as for an icon button.
    /// a1pa's keys for its action: the user's show in their place, none if taken away
    /// (`hints::shown`).
    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = crate::hints::shown(shortcut.into());
        self
    }

    /// Keys read from the window's keymap as bound now (the user's keys already): shown as
    /// given, never looked up again.
    pub fn bound_shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// Kept out of sight until the element of group `group` (its row) is hovered, or the
    /// button has the keyboard's focus: a list of rows shows one action at a time.
    pub fn reveal_on_hover(mut self, group: impl Into<SharedString>) -> Self {
        self.reveal_group = Some(group.into());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut colors = palette(self.variant, &theme);
        if self.faint {
            colors.fg = theme.text_faint;
        }
        let focus = control_focus(&self.id, window, cx);
        // A disabled button that says why can still be reached, to read it.
        let reachable = !self.disabled || self.tooltip.is_some();
        let ring = reachable && focus_visible(cx) && focus.is_focused(window);
        let reason = self.tooltip.clone().filter(|_| self.disabled && ring);
        let text = match self.size {
            ButtonSize::Sm => TextSize::Sm,
            ButtonSize::Md => TextSize::Md,
        };
        let padding = match self.size {
            ButtonSize::Sm => space::S3,
            ButtonSize::Md => space::S4,
        };
        let interactive = !self.disabled && !self.busy;
        // Cmd/Ctrl held: its keys show under it, over what is below, taking no room.
        let hint = self
            .shortcut
            .clone()
            .filter(|_| interactive && !ring && shortcut_hints(cx))
            .filter(|keys| keys.starts_with("secondary-"));
        let shortcut = self.shortcut.clone();

        div()
            .id(self.id)
            .group(CONTROL_GROUP)
            .relative()
            .flex()
            // In a tight row the label truncates rather than pushing its neighbours out.
            .min_w_0()
            .items_center()
            .justify_center()
            .gap(space::S2)
            .h(self.size.height())
            .px(padding)
            .rounded(radius::SM)
            .font_weight(FontWeight::MEDIUM)
            .text_scale(text)
            .text_color(colors.fg)
            .when(self.full_width, |this| this.w_full())
            .when_some(colors.bg, |this, bg| this.bg(bg))
            .when(interactive, |this| {
                let hover_fg = colors.hover_fg;
                this.track_focus(&focus)
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.hover_bg).text_color(hover_fg))
                    .active(|style| style.bg(colors.pressed_bg))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        note_pointer(window, cx);
                        window.prevent_default();
                    })
                    .when_some(self.on_click, |this, handler| {
                        this.on_click(move |event, window, cx| handler(event, window, cx))
                    })
            })
            .when(self.disabled && reachable, |this| this.track_focus(&focus))
            .when(self.disabled, |this| this.opacity(opacity::DISABLED))
            .when_some(self.reveal_group.filter(|_| !ring), |this, group| {
                this.opacity(0.)
                    .group_hover(group, |style| style.opacity(1.))
            })
            .when_some(self.icon, |this, icon| {
                this.child(
                    svg()
                        .path(icon.path())
                        .size(size::ICON_MD)
                        .flex_none()
                        .text_color(colors.fg)
                        .when(interactive, |svg| {
                            svg.group_hover(CONTROL_GROUP, |style| {
                                style.text_color(colors.hover_fg)
                            })
                        }),
                )
            })
            .child(OneLine::new(self.label))
            .when_some(self.detail, |this, detail| {
                this.child(
                    div()
                        // A line's parent in a row is a flex container (`OneLine`).
                        .flex()
                        .min_w_0()
                        // In a tight row, it gives way before the label, which names the button.
                        .map(|mut d| {
                            d.style().flex_shrink = Some(DETAIL_SHRINK);
                            d
                        })
                        .font_weight(FontWeight::NORMAL)
                        .text_color(theme.text_faint)
                        .child(OneLine::new(detail)),
                )
            })
            .when_some(self.trail, |this, icon| {
                this.child(
                    svg()
                        .path(icon.path())
                        .size(size::ICON_SM)
                        .flex_none()
                        .text_color(theme.text_faint),
                )
            })
            .when_some(self.menu, |this, open| {
                this.when(open, |this| {
                    this.bg(colors.hover_bg).text_color(colors.hover_fg)
                })
                .child(
                    svg()
                        .path(IconName::ChevronDown.path())
                        .size(size::ICON_SM)
                        .flex_none()
                        .text_color(theme.text_faint),
                )
            })
            .when(ring, |this| this.child(focus_ring(radius::SM, cx)))
            .when_some(self.tooltip, |this, tooltip| {
                this.tooltip(Tooltip::builder(tooltip, shortcut))
            })
            // The keyboard never sees the hover tooltip: why it is disabled shows below.
            .when_some(reason, |this, reason| {
                let theme = cx.theme().clone();
                this.child(
                    div().absolute().top_full().left_0().child(
                        deferred(
                            anchored()
                                .snap_to_window_with_margin(space::S2)
                                .child(div().pt(space::S2).child(bubble(&reason, None, &theme))),
                        )
                        .with_priority(1),
                    ),
                )
            })
            .when_some(hint, |this, keys| {
                let (at, corner) = match self.hint_end {
                    true => (div().absolute().top_full().right_0(), Corner::TopRight),
                    false => (div().absolute().top_full().left_0(), Corner::TopLeft),
                };
                this.child(
                    at.child(
                        deferred(
                            anchored()
                                .anchor(corner)
                                .snap_to_window_with_margin(space::S2)
                                .child(div().pt(space::S1).child(Kbd::keystroke(held_off(&keys)))),
                        )
                        .with_priority(1),
                    ),
                )
            })
    }
}
