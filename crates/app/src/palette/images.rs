//! The "Image model" setting in the window's palette (`alpaa_engine::image_gen`): its section,
//! and with two connectors or more that make images, automatic and each one first, but the
//! choice in force.

use alpaa_engine::config::Config;
use alpaa_engine::setting_list::Setting;

use super::entries::{Does, Entry};
use super::settings::{open, value};

/// The "Image model" setting, while a connector makes images: its section, and with two or
/// more, automatic and each one asked first.
pub(super) fn images(cfg: &Config, out: &mut Vec<Entry>) {
    use alpaa_engine::image_gen::{self, said};
    let makers = image_gen::ordered(cfg);
    if makers.is_empty() {
        return;
    }
    out.push(open(said::image_model(), Setting::ImageModel));
    if makers.len() < 2 {
        return;
    }
    // The choice in force is not offered again: automatic while it is, the first of the user's
    // order while there is one.
    let chosen = image_gen::chosen(cfg);
    if chosen {
        out.push(value(
            said::image_model(),
            said::image_model_auto(),
            "automatique automatic",
            Does::ImageOrder(Vec::new()),
        ));
    }
    let first = chosen.then(|| makers[0].id.as_str());
    for c in makers.iter().filter(|c| Some(c.id.as_str()) != first) {
        out.push(value(
            said::image_model(),
            // Allocated: the entry's words, once per palette opened.
            &said::image_model_first().replace("{name}", &alpaa_engine::providers::titled(c)),
            "d'abord first",
            Does::ImageOrder(image_gen::moved(cfg, &c.id, isize::MIN)),
        ));
    }
}
