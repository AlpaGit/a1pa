//! Browser defaults that accept an exact value, applied on Enter or when the field is left.

use super::Settings;
use crate::model::Model;
use alpaa_ui::{ActiveTheme, TextArea, TextAreaEvent, TextSize, radius, size, space};
use gpui::{AppContext, Context, Div, Entity, ParentElement, Styled, Subscription, Window, div};

pub(super) struct Fields {
    pub search: Entity<TextArea>,
    pub zoom: Entity<TextArea>,
    pub width: Entity<TextArea>,
    pub height: Entity<TextArea>,
}

impl Fields {
    pub fn new(
        model: &Entity<Model>,
        window: &mut Window,
        cx: &mut Context<Settings>,
    ) -> (Self, Vec<Subscription>) {
        let prefs = model.read(cx).engine.config().browser;
        let field = |value: String, window: &mut Window, cx: &mut Context<Settings>| {
            cx.new(|cx| {
                let mut input = TextArea::new(window, cx)
                    .min_lines(1)
                    .max_lines(1)
                    .text_size(TextSize::Sm);
                input.set_text(value, cx);
                input
            })
        };
        let (w, h) = prefs.viewport().unwrap_or((1280, 800));
        let fields = Self {
            search: field(prefs.search().to_owned(), window, cx),
            zoom: field(prefs.zoom().to_string(), window, cx),
            width: field(w.to_string(), window, cx),
            height: field(h.to_string(), window, cx),
        };
        // One subscription per editor, retained by the settings until their window closes.
        let subs = [&fields.search, &fields.zoom, &fields.width, &fields.height]
            .into_iter()
            .map(|input| {
                cx.subscribe(input, |p: &mut Settings, _, event, cx| {
                    if matches!(event, TextAreaEvent::Submit | TextAreaEvent::Blurred) {
                        p.apply_browser_fields(cx);
                    }
                })
            })
            .collect();
        (fields, subs)
    }
}

impl Settings {
    fn apply_browser_fields(&mut self, cx: &mut Context<Self>) {
        let fields = &self.browser_fields;
        let search = fields.search.read(cx).text();
        let zoom = fields
            .zoom
            .read(cx)
            .text()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && (0.25..=5.).contains(n));
        let viewport = fields
            .width
            .read(cx)
            .text()
            .parse::<u32>()
            .ok()
            .zip(fields.height.read(cx).text().parse::<u32>().ok())
            .filter(|(w, h)| *w > 0 && *h > 0);
        self.model.read(cx).engine.set_config(|c| {
            if search.contains("%s") {
                c.browser
                    .set_text("search", search, "https://duckduckgo.com/?q=%s");
            }
            if let Some(zoom) = zoom {
                c.browser.set_zoom(zoom);
            }
            if c.browser.viewport().is_some()
                && let Some(viewport) = viewport
            {
                c.browser.set_viewport(Some(viewport));
            }
        });
    }

    pub(super) fn set_browser_fixed(&mut self, fixed: bool, cx: &mut Context<Self>) {
        let dimensions = self
            .browser_fields
            .width
            .read(cx)
            .text()
            .parse::<u32>()
            .ok()
            .zip(
                self.browser_fields
                    .height
                    .read(cx)
                    .text()
                    .parse::<u32>()
                    .ok(),
            )
            .filter(|(width, height)| *width > 0 && *height > 0);
        let viewport = fixed.then(|| dimensions.unwrap_or((1280, 800)));
        if let Some((width, height)) = viewport
            && dimensions.is_none()
        {
            // Invalid text is replaced with the actual applied dimensions on this explicit
            // mode choice; valid dimensions retain their editors and are never reset.
            self.browser_fields
                .width
                .update(cx, |field, cx| field.set_text(width.to_string(), cx));
            self.browser_fields
                .height
                .update(cx, |field, cx| field.set_text(height.to_string(), cx));
        }
        self.model
            .read(cx)
            .engine
            .set_config(|config| config.browser.set_viewport(viewport));
        cx.notify();
    }

    pub(super) fn browser_input(&self, input: &Entity<TextArea>, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        div()
            .w(size::SIDE_PANEL)
            .max_w_full()
            .min_w_0()
            .px(space::S2)
            .py(space::S1)
            .bg(theme.bg_active)
            .rounded(radius::SM)
            // Shared editor entity, not a second copy of the value.
            .child(input.clone())
    }
}
