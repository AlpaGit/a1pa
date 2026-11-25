//! The `image-shown` scenario: a conversation whose agent checked a page and showed the user its
//! screenshots (`show_image`): one alone with its line, then three of different shapes in a row.
//! Logged as the tool logs it (the call, then the answer that says where each image is kept and
//! its size, the record's images with it); the pictures are drawn here, plain pages of blocks.

use alpaa_core::{Kind, Pick};
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::config::{ConnectorConfig, ConnectorKind};
use crate::show_image::Kept;

pub(super) fn image_shown(engine: &Engine) {
    engine.add_connector(ConnectorConfig {
        id: "anthropic-key".into(),
        kind: ConnectorKind::AnthropicApi,
        name: "Clé Anthropic".into(),
        key: Some("sk-ant-demo".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    });
    let meta = engine.create();
    engine.rename(&meta.id, "Vérifier la page d'accueil".into());
    let (Some(home), Some(desk), Some(tablet), Some(phone)) = (
        kept(engine, 640, 400, false),
        kept(engine, 640, 400, true),
        kept(engine, 410, 590, true),
        kept(engine, 195, 422, true),
    ) else {
        return;
    };
    let one = crate::show_image::said(&[home], &[]);
    let three = crate::show_image::said(&[desk, tablet, phone], &[]);
    // The answers as the journal keeps them, the images in the records as a turn logs them.
    let echo = |text: &str| {
        let mut msg = NewMsg::new(Kind::Echo, text);
        msg.images = crate::image_gen::kept_ids(text);
        msg
    };
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(
                Kind::User,
                "Vérifie la page d'accueil en clair et en sombre, sur les trois largeurs, et montre-moi.",
            ),
            NewMsg::new(
                Kind::Tool,
                r#"show_image {"images":[".a1pa/screenshots/home-light.png"],"caption":"La page d'accueil en thème clair, à 1280 px."}"#,
            ),
            echo(&one),
            NewMsg::new(
                Kind::Tool,
                r#"show_image {"images":[".a1pa/screenshots/home-dark.png",".a1pa/screenshots/home-tablet.png",".a1pa/screenshots/home-phone.png"],"caption":"En thème sombre : bureau, tablette et téléphone."}"#,
            ),
            echo(&three),
            NewMsg::new(
                Kind::Agent,
                "Tout tient sur les trois largeurs. Sur téléphone, le menu passe sous le titre ; rien ne déborde.",
            ),
        ],
    );
    engine.set_pick(
        &meta.id,
        Pick {
            connector: "anthropic-key".into(),
            model: "claude-sonnet-5-5".into(),
            effort: None,
            speed: None,
        },
    );
    engine.inner.emit_connectors();
}

/// A page of `w` by `h` pixels drawn, kept in the store as the tool keeps an image: its name
/// and its size. None: the store refused it (said in the log).
fn kept(engine: &Engine, w: u32, h: u32, dark: bool) -> Option<Kept> {
    let (bg, bar, block, accent) = match dark {
        true => ([16, 16, 16], [30, 30, 30], [38, 38, 38], [240, 96, 158]),
        false => (
            [246, 246, 246],
            [226, 226, 226],
            [214, 214, 214],
            [192, 38, 109],
        ),
    };
    let header = h / 10;
    let pad = w / 16;
    let picture = image::RgbImage::from_fn(w, h, |x, y| {
        let inside = |x0: u32, y0: u32, x1: u32, y1: u32| x >= x0 && x < x1 && y >= y0 && y < y1;
        let px = if y < header {
            if inside(pad, header / 3, pad + w / 8, header * 2 / 3) {
                accent
            } else {
                bar
            }
        } else if inside(pad, header + pad, w - pad, header + pad + h / 4) {
            block
        } else if inside(pad, h * 11 / 20, w - pad, h * 11 / 20 + h / 40)
            || inside(pad, h * 12 / 20, w * 2 / 3, h * 12 / 20 + h / 40)
        {
            bar
        } else if inside(pad, h * 3 / 4, w / 2 - pad / 2, h - pad)
            || inside(w / 2 + pad / 2, h * 3 / 4, w - pad, h - pad)
        {
            block
        } else {
            bg
        };
        image::Rgb(px)
    });
    // Allocated: the PNG's bytes, once per picture of the scenario.
    let mut bytes = Vec::new();
    picture
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .ok()?;
    let hex = engine
        .inner
        .files
        .put(&bytes)
        .map_err(|e| tracing::warn!("a scenario's picture was not kept: {e}"))
        .ok()?;
    Some(Kept {
        named: engine.inner.files.link(&hex, Some("png")),
        size: Some((w, h)),
    })
}
