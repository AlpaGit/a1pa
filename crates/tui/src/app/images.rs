//! The background tasks' models in the terminal's palette, found once words are typed: the
//! "Image model" (`alpaa_engine::image_gen`), with two connectors or more that make images,
//! automatic and each one asked first (the host says which connectors make them,
//! `ConnectorView::images`: a client is sent no key); the commit messages' model, automatic or
//! each model of each connector, as the window's page offers them.

use alpaa_core::Pick;
use alpaa_engine::image_gen::{self, said};
use alpaa_engine::setting_list::words;

use super::{App, Entry};
use crate::port::Port;

impl<P: Port> App<P> {
    pub(super) fn image_entries(&self, out: &mut Vec<Entry>) {
        // Borrowed: the views the host sent, in the connectors' order.
        let mut makers: Vec<_> = self.connectors.iter().filter(|v| v.images).collect();
        if makers.len() < 2 {
            return;
        }
        image_gen::sort(&self.order.image_order, &mut makers, |v| &v.config.id);
        // Allocated: each line's words, once per palette drawn.
        let entry = |value: &str| said::image_model_entry().replace("{value}", value);
        // The choice in force is not offered again: automatic while it is, the first of the
        // user's order while there is one.
        let mine = image_gen::mine(
            &self.order.image_order,
            makers.iter().map(|v| v.config.id.as_str()),
        );
        if mine {
            out.push(Entry::ImageOrder(
                Vec::new(),
                entry(said::image_model_auto()),
            ));
        }
        // Owned: the order now, each entry's own written from it.
        let ids: Vec<String> = makers.iter().map(|v| v.config.id.clone()).collect();
        for (k, v) in makers.into_iter().enumerate() {
            if mine && k == 0 {
                continue;
            }
            // Allocated: the entry's words, once per palette drawn.
            let first = said::image_model_first()
                .replace("{name}", &alpaa_engine::providers::titled(&v.config));
            out.push(Entry::ImageOrder(
                // Cloned: each entry keeps the order it writes.
                image_gen::moved_in(ids.clone(), &v.config.id, isize::MIN),
                entry(&first),
            ));
        }
    }

    /// The commit messages' model: automatic, and each model of each connector with its account,
    /// but the choice in force.
    pub(super) fn commit_entries(&self, out: &mut Vec<Entry>) {
        if self.connectors.is_empty() {
            return;
        }
        let chosen = self.order.commit_model.as_ref();
        // Allocated: each line's words, once per palette drawn.
        let entry = |value: &str| words::commit_model_entry().replace("{value}", value);
        if chosen.is_some() {
            out.push(Entry::CommitModel(None, entry(words::commit_model_auto())));
        }
        for v in &self.connectors {
            let offer = alpaa_engine::connect::Offering::of(v);
            let models = offer.models();
            let account = alpaa_engine::providers::titled(&v.config);
            for m in alpaa_engine::picks::ordered(&v.config.id, &models, &self.order) {
                if chosen.is_some_and(|p| p.connector == v.config.id && p.model == m) {
                    continue;
                }
                // Owned: the entry keeps the pick it sets, and its words.
                let pick = Pick {
                    connector: v.config.id.clone(),
                    model: m.to_string(),
                    effort: None,
                    speed: None,
                };
                let label = format!("{}, {account}", offer.label(m, crate::texts::demo()));
                out.push(Entry::CommitModel(Some(pick), entry(&label)));
            }
        }
    }
}
