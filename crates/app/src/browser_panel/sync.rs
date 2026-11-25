//! Cached browser state joins a window only while its conversation is shown.

use super::*;

impl BrowserPanel {
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        // The small owned label changes only on a new phase or whole MiB, outside render.
        let installation = model
            .engine
            .browser_installing()
            .map(alpaa_engine::browser::said::installation)
            .map(gpui::SharedString::from);
        let installation_changed = installation != self.installation;
        self.installation = installation;
        let serving = model.engine.browser_serving();
        // Its words follow the interface's language too.
        let lang = alpaa_engine::lang::current();
        let serving_changed = (serving, lang) != (self.serving, self.serving_lang);
        if serving_changed {
            use alpaa_engine::browser::{Serving, said};
            self.serving = serving;
            self.serving_lang = lang;
            let offered = match serving {
                Serving::Asking(browser) | Serving::User(browser) | Serving::Own(Some(browser)) => {
                    Some(browser)
                }
                Serving::Idle | Serving::Own(None) => None,
            };
            // Owned words, once a change of what serves: shared by each draw after it.
            self.yours = offered.map(|browser| said::yours(browser).into());
            self.asking = match serving {
                Serving::Asking(browser) => Some(said::asking(browser).into()),
                _ => None,
            };
        }
        if self.owner != model.current {
            self.proposals.clear();
            if let (Some(owner), Some(page)) = (&self.owner, self.shown.take()) {
                let work = model.engine.browser_command(
                    owner,
                    Command::Show {
                        page,
                        // Owned by the runtime command.
                        viewer: self.viewer.clone(),
                        visible: false,
                    },
                );
                cx.spawn(async move |_, _| {
                    let _ = work.await;
                })
                .detach();
            }
            // Owned: the panel tracks the conversation independently of the model's borrow.
            self.owner = model.current.clone();
            self.selected = None;
            self.retire_picture();
            self.annotation = None;
            self.error = None;
        }
        let tabs = self
            .owner
            .as_deref()
            .map(|owner| model.engine.browser_tabs(owner))
            .unwrap_or_default();
        let proposals = self
            .owner
            .as_deref()
            .map(|owner| model.engine.browser_previews(owner))
            .unwrap_or_default();
        let proposals_changed = proposals != self.proposals;
        self.proposals = proposals;
        let fixed_viewport = model.engine.browser_viewport();
        let changed = self.tabs.len() != tabs.len()
            || self.tabs.iter().zip(&tabs).any(|(a, b)| {
                a.number != b.number
                    || a.url != b.url
                    || a.title != b.title
                    || a.loading != b.loading
                    || a.controlled != b.controlled
                    || a.recording != b.recording
                    || a.zoom != b.zoom
                    || a.appearance != b.appearance
                    || a.picture.serial != b.picture.serial
            });
        let address_changed = self.tab().map(|t| &t.url)
            != tabs
                .iter()
                .find(|t| Some(t.number) == self.selected)
                .map(|t| &t.url);
        self.tabs = tabs;
        if !self.tabs.iter().any(|t| Some(t.number) == self.selected) {
            self.selected = self.tabs.last().map(|t| t.number);
        }
        if self
            .annotation
            .as_ref()
            .is_some_and(|s| Some(s.page) != self.selected)
        {
            self.annotation = None;
        }
        let showing = (self.active && self.open)
            .then_some(self.selected)
            .flatten();
        if self.shown != showing {
            self.renewed = std::time::Instant::now();
            self.retire_picture();
            self.viewport = None;
            if let Some(page) = self.shown.take() {
                self.send(
                    Command::Show {
                        page,
                        // Owned by the runtime command.
                        viewer: self.viewer.clone(),
                        visible: false,
                    },
                    cx,
                );
            }
            self.shown = showing;
            if let Some(page) = showing {
                self.send(
                    Command::Show {
                        page,
                        // Owned by the runtime command.
                        viewer: self.viewer.clone(),
                        visible: true,
                    },
                    cx,
                );
            }
        }
        if let Some(page) = showing
            && self.renewed.elapsed() >= Duration::from_secs(2)
        {
            self.renewed = std::time::Instant::now();
            self.send(
                Command::Show {
                    page,
                    // Owned by the runtime heartbeat; the panel retains its stable identifier.
                    viewer: self.viewer.clone(),
                    visible: true,
                },
                cx,
            );
        }
        if !self.address_dirty && (address_changed || self.address.read(cx).text().is_empty()) {
            self.address.update(cx, |field, cx| {
                // Owned by the address editor: it cannot borrow the snapshot.
                field.set_text(self.tab().map_or("", |t| &t.url).to_owned(), cx);
            });
        }
        let bounds = self.bounds.get();
        let viewport = fixed_viewport
            .or_else(|| self.annotation.as_ref().map(|s| s.viewport))
            .unwrap_or((
                f32::from(bounds.size.width).round() as u32,
                f32::from(bounds.size.height).round() as u32,
            ));
        if let Some(page) = self.selected
            && self.open
            && viewport.0 > 0
            && viewport.1 > 0
            && self.viewport != Some(viewport)
        {
            self.viewport = Some(viewport);
            self.send(
                Command::Viewport {
                    page,
                    width: viewport.0,
                    height: viewport.1,
                },
                cx,
            );
        }
        if let Some(tab) = self.tab() {
            let key = (tab.number, tab.picture.serial);
            if self.picture.as_ref().map(|(n, s, _)| (*n, *s)) != Some(key)
                && let Some(jpeg) = &tab.picture.jpeg
            {
                // GPUI owns encoded bytes and decodes away from render; its Image API requires
                // a Vec, so copy just once per new frame, never once per paint.
                let image = Image::from_bytes(ImageFormat::Jpeg, jpeg.as_ref().clone());
                // Shared across the UI and GPUI's decoder thread until this frame is painted.
                if let Some((n, serial, existing)) = &mut self.picture
                    && existing.id() == image.id()
                {
                    *n = key.0;
                    *serial = key.1;
                } else {
                    self.retire_picture();
                    self.picture = Some((key.0, key.1, Arc::new(image)));
                }
            }
        }
        if changed || proposals_changed || installation_changed || serving_changed {
            cx.notify();
        }
    }
}
