//! A transient message, typically "Conversation deleted", with Undo (AGENTS.md §3: undo rather than
//! confirm). The app places it and owns its timer; this is the surface, which floats (its shadow)
//! and comes in, or goes, by a fade and a slight slide (AGENTS.md §4: motion explains a change of
//! state; none under "reduce motion").

use std::rc::Rc;

use gpui::{
    Animation, AnimationExt, App, ClickEvent, ElementId, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, Styled, Window, div, prelude::FluentBuilder,
};

use crate::components::button::{Button, ButtonSize, ClickHandler};
use crate::components::icon_button::IconButton;
use crate::icon::{Icon, IconName, IconSize};
use crate::strings;
use crate::theme::{ActiveTheme, StyledExt, TextSize, motion, radius, size, space};

#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    message: SharedString,
    icon: Option<IconName>,
    action: Option<(SharedString, ClickHandler)>,
    on_dismiss: Option<ClickHandler>,
    /// Plays its way out rather than in; its action, by its label, and its close button drawn as
    /// they were, inert.
    leaving: Option<Option<SharedString>>,
    /// Laid in a band of its own rather than floating: no shadow (AGENTS.md §4).
    docked: bool,
}

impl Toast {
    pub fn new(id: impl Into<ElementId>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            message: message.into(),
            icon: None,
            action: None,
            on_dismiss: None,
            leaving: None,
            docked: false,
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The one action of the toast, such as "Undo".
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(handler)));
        self
    }

    /// Adds a close button.
    pub fn on_dismiss(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    /// The toast that just went, drawn a moment more as it was (`action`: its action's label)
    /// with nothing to click, hover or catch the pointer: it fades out and slides back down by
    /// the few pixels it came up by.
    pub fn leaving(mut self, action: Option<SharedString>) -> Self {
        self.leaving = Some(action);
        self
    }

    /// In a band of its own, where it covers nothing: drawn without the shadow of what floats.
    pub fn docked(mut self) -> Self {
        self.docked = true;
        self
    }
}

impl RenderOnce for Toast {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Copied out of the theme: the colors this surface uses, not the whole theme; the shadow
        // is the theme's own short list, built for this frame. Docked, a slight change of
        // background sets it apart, as the composer is, and no shadow.
        let (raised, shadow, text, muted, still) = {
            let theme = cx.theme();
            (
                if self.docked {
                    theme.bg_surface
                } else {
                    theme.bg_raised
                },
                (!self.docked).then(|| theme.floating_shadow()),
                theme.text,
                theme.text_muted,
                theme.reduce_motion,
            )
        };
        let leaving = self.leaving.is_some();
        let id = self.id;
        let surface = div()
            // A share of the id: its buttons' ids are made from it below.
            .id(id.clone())
            .flex()
            // Too narrow for the line and its actions (a small window, the git panel beside):
            // the actions go under it, at the right, rather than squeezing it a word per line.
            .flex_wrap()
            .items_center()
            .content_center()
            .gap_x(space::S3)
            .gap_y(space::S1)
            .min_h(size::TOAST_HEIGHT)
            .pl(space::S4)
            .pr(space::S2)
            .py(space::S1)
            .rounded(radius::MD)
            .bg(raised)
            .when_some(shadow, |this, shadow| this.shadow(shadow))
            .text_color(text)
            .text_scale(TextSize::Md)
            // Clicks stop here, never the wheel: what scrolls under it still scrolls. Leaving, it
            // catches nothing.
            .when(!leaving, |this| this.block_mouse_except_scroll())
            .when_some(self.icon, |this, icon| {
                this.child(Icon::new(icon).size(IconSize::Md).color(muted))
            })
            // All the room its actions leave, wrapped there; narrower than its least, the
            // actions go under it.
            .child(
                div()
                    .flex_1()
                    .min_w(size::TOAST_LINE_MIN)
                    .child(self.message),
            )
            .when(
                self.action.is_none() && self.on_dismiss.is_none() && !leaving,
                |this| this.pr(space::S4),
            )
            .child(
                div()
                    .flex_none()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .when_some(self.action, |this, (label, handler)| {
                        this.child(
                            Button::new(child_id(&id, "action"), label)
                                .link()
                                .size(ButtonSize::Sm)
                                .on_click(move |event, window, cx| handler(event, window, cx)),
                        )
                    })
                    .when_some(self.on_dismiss, |this, handler| {
                        this.child(
                            IconButton::new(
                                child_id(&id, "dismiss"),
                                IconName::X,
                                strings::word(strings::Word::Dismiss),
                            )
                            .on_click(move |event, window, cx| handler(event, window, cx)),
                        )
                    })
                    // Leaving: its action as it was, without a click, a hover or its dimming,
                    // and its close button's icon, where the button was.
                    .when_some(self.leaving, |this, action| {
                        this.when_some(action, |this, label| {
                            this.child(
                                Button::new(child_id(&id, "action"), label)
                                    .link()
                                    .size(ButtonSize::Sm)
                                    .busy(true),
                            )
                        })
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(ButtonSize::Sm.height())
                                .child(Icon::new(IconName::X).size(IconSize::Md).color(muted)),
                        )
                    }),
            );

        // From below, by a step of the grid: enough to say where it comes from, too little to
        // reach what lies under it (the app leaves it that room).
        let slide = f32::from(space::S2);
        match (still, leaving) {
            (true, _) => surface.into_any_element(),
            (false, false) => surface
                .with_animation(
                    "toast-in",
                    Animation::new(motion::BASE).with_easing(motion::ease_out),
                    move |surface, t| surface.opacity(t).top(gpui::px(slide * (1. - t))),
                )
                .into_any_element(),
            (false, true) => surface
                .with_animation(
                    "toast-out",
                    Animation::new(motion::FAST).with_easing(motion::ease_out),
                    move |surface, t| surface.opacity(1. - t).top(gpui::px(slide * t)),
                )
                .into_any_element(),
        }
    }
}

fn child_id(parent: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Box::new(parent.clone()), name.into())
}
