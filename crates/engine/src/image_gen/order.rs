//! Who makes images, and in what order (the "Image model" setting, `Config::image_order`): an
//! OpenAI key, a server of the user's set up from the preset of a service whose Images API takes
//! OpenAI's endpoint (`Maker::of_preset`), and a ChatGPT account through Codex's own image tool.
//! Automatic, the default: the conversation's own
//! connector first when it makes images, then the connectors' order; the user's order, once
//! set, as it is (the conversation's own taking its place in it), the makers it leaves out
//! after it in the connectors' order.

use alpaa_connectors::ApiConfig;
use alpaa_connectors::image_gen::{self, Maker, Route};

use crate::config::{Config, ConnectorConfig, ConnectorKind};

/// How a connector makes images.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// An Images API, with the connector's key.
    Api(Maker),
    /// A ChatGPT account, by its Codex (`CodexCli::make_image`).
    Codex,
}

impl Way {
    /// How many images it makes one from.
    pub fn most_images(self) -> usize {
        match self {
            Way::Api(maker) => maker.most_images(),
            Way::Codex => image_gen::CODEX_MOST_IMAGES,
        }
    }

    /// The model a scenario's picture is said made by.
    pub fn model(self) -> &'static str {
        match self {
            Way::Api(maker) => maker.models()[0],
            Way::Codex => image_gen::CODEX_MODEL,
        }
    }
}

/// How connector `c` makes images; None: it makes none (no key, or a service whose API is not
/// one a1pa knows to take this endpoint).
pub fn maker_of(c: &ConnectorConfig) -> Option<Way> {
    if c.kind == ConnectorKind::ChatgptAccount {
        return Some(Way::Codex);
    }
    c.key.as_deref().map(str::trim).filter(|k| !k.is_empty())?;
    match c.kind {
        ConnectorKind::OpenaiApi => Some(Way::Api(Maker::OpenAi)),
        ConnectorKind::Server => {
            Maker::of_preset(c.server.as_ref()?.preset.as_deref()?).map(Way::Api)
        }
        _ => None,
    }
}

/// How an image request reaches connector `c`, made by `maker`.
pub(super) fn route(c: &ConnectorConfig, maker: Maker) -> Route {
    // Owned: the route outlives the settings' lock (a key, an address, a few headers).
    let key = c.key.as_deref().map(str::trim).unwrap_or_default();
    let api = ApiConfig::new(key);
    let api = match &c.base_url {
        Some(url) => api.with_base_url(url.clone()),
        None => api,
    };
    let headers = c
        .server
        .as_ref()
        .map(|s| {
            s.headers
                .iter()
                .map(|(n, v)| (n.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default();
    Route {
        api,
        maker,
        headers,
    }
}

/// The connectors that make images, in the order the settings ask them (no conversation's own
/// put first): the user's order, then the others in the connectors' order.
pub fn ordered(cfg: &Config) -> Vec<&ConnectorConfig> {
    // Allocated: a few borrowed rows, once per call.
    let mut list: Vec<&ConnectorConfig> = cfg
        .connectors
        .iter()
        .filter(|c| maker_of(c).is_some())
        .collect();
    sort(&cfg.image_order, &mut list, |c| &c.id);
    list
}

/// Whether `order` is the user's in force: it names one of `makers` at least (an order left
/// naming only connectors gone, or that make no image any more, is automatic again).
pub fn mine<'a>(order: &[String], mut makers: impl Iterator<Item = &'a str>) -> bool {
    !order.is_empty() && makers.any(|id| order.iter().any(|o| o == id))
}

/// Whether the settings' order is the user's in force (`mine`).
pub fn chosen(cfg: &Config) -> bool {
    mine(
        &cfg.image_order,
        ordered(cfg).into_iter().map(|c| c.id.as_str()),
    )
}

/// `makers` (in the connectors' order) in `order`, the ones it leaves out after it: a client,
/// sent no key, sorts the connectors the host says make images (`ConnectorView::images`).
pub fn sort<T>(order: &[String], makers: &mut [T], id: impl Fn(&T) -> &str) {
    // A stable sort: those the order leaves out keep the connectors' order, after it.
    makers.sort_by_key(|m| order.iter().position(|o| o == id(m)).unwrap_or(usize::MAX));
}

/// The order with connector `id` moved `by` places (never past the ends), from the order now:
/// what the settings' arrows and a palette's "first" write. `by` of `isize::MIN` puts it first.
pub fn moved(cfg: &Config, id: &str, by: isize) -> Vec<String> {
    // Owned: the order written to the settings.
    let ids = ordered(cfg).iter().map(|c| c.id.clone()).collect();
    moved_in(ids, id, by)
}

/// `ids`, the makers in their order now, with `id` moved `by` places (`moved`).
pub fn moved_in(mut ids: Vec<String>, id: &str, by: isize) -> Vec<String> {
    if let Some(at) = ids.iter().position(|i| i == id) {
        let to = at.saturating_add_signed(by).min(ids.len() - 1);
        let one = ids.remove(at);
        ids.insert(to, one);
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ServerSettings;

    fn connector(id: &str, kind: ConnectorKind, preset: Option<&str>) -> ConnectorConfig {
        ConnectorConfig {
            id: id.into(),
            kind,
            name: id.into(),
            key: Some("k".into()),
            base_url: None,
            config_dir: None,
            server: preset.map(|p| ServerSettings {
                preset: Some(p.into()),
                ..ServerSettings::default()
            }),
            agent: None,
            cli: None,
            own_models: None,
        }
    }

    /// An OpenAI key, a server of a service with an Images API and a ChatGPT account make images,
    /// a server of another service or without its key, or a Claude account, none; the user's
    /// order comes first, the others after it as the connectors are listed; a move never passes
    /// the ends.
    #[test]
    fn the_makers_come_in_the_users_order_then_the_connectors() {
        let mut cfg = Config {
            connectors: vec![
                connector("o", ConnectorKind::OpenaiApi, None),
                connector("g", ConnectorKind::Server, Some("google")),
                connector("r", ConnectorKind::Server, Some("openrouter")),
                connector("a", ConnectorKind::AnthropicApi, None),
                connector("x", ConnectorKind::Server, Some("xai")),
                connector("c", ConnectorKind::ChatgptAccount, None),
                connector("cl", ConnectorKind::AnthropicAccount, None),
            ],
            ..Config::default()
        };
        let ids =
            |cfg: &Config| -> Vec<String> { ordered(cfg).iter().map(|c| c.id.clone()).collect() };
        assert_eq!(ids(&cfg), ["o", "g", "x", "c"]);
        cfg.image_order = vec!["x".into(), "gone".into()];
        assert_eq!(ids(&cfg), ["x", "o", "g", "c"]);
        assert_eq!(moved(&cfg, "g", isize::MIN), ["g", "x", "o", "c"]);
        assert_eq!(moved(&cfg, "x", 1), ["o", "x", "g", "c"]);
        assert_eq!(moved(&cfg, "g", 5), ["x", "o", "c", "g"]);
        cfg.connectors[4].key = Some(" ".into());
        assert_eq!(ids(&cfg), ["o", "g", "c"]);
    }
}
