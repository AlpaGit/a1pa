//! Images made through an Images API that takes OpenAI's endpoint (docs/CONNECTORS.md §6.19),
//! against canned answers on a local server: OpenAI's own, and the services a server of the
//! user's reaches from their presets, each in its own fields.

use alpaa_connectors::ApiConfig;
use alpaa_connectors::image_gen::{self, Maker, Route};
use base64::Engine as _;
use common::{Reply, Server};
use serde_json::json;

use crate::common;

/// OpenAI's Images API at `api`, as an API key reaches it.
fn openai(api: ApiConfig) -> Route {
    Route {
        api,
        maker: Maker::OpenAi,
        headers: Vec::new(),
    }
}

/// An image made by OpenAI's Images API (developers.openai.com, API reference, read
/// 2026-11-12): a model the key lacks is passed for the next, the image comes back decoded with
/// its tokens; one made from an image goes to the edits endpoint, the image in the body as a
/// data URL (read 2026-11-12); a prompt the provider refuses is said so, in its words.
#[tokio::test]
async fn an_image_is_made_by_the_first_model_the_key_has() {
    let png = [0x89u8, b'P', b'N', b'G', 1, 2, 3];
    let made = json!({"created": 1, "data": [{"b64_json": base64::engine::general_purpose::STANDARD.encode(png)}],
        "usage": {"input_tokens": 12, "input_tokens_details": {"text_tokens": 12, "image_tokens": 0}, "output_tokens": 4160, "total_tokens": 4172}});
    let lacking = || {
        Reply::error(
            404,
            json!({"error": {"message": "The model `gpt-image-2.6-flare` does not exist or you do not have access to it.", "code": "model_not_found"}}),
        )
    };
    // No access to the next one (403, in the same words): the one after is tried.
    let no_access = Reply::error(
        403,
        json!({"error": {"message": "Your project does not have access to model gpt-image-2.5-flare.", "code": "model_not_found"}}),
    );
    let server = Server::start(vec![lacking(), no_access, Reply::error(200, made.clone())]).await;
    let api = ApiConfig::new("sk-test-openai-key-0123456789").with_base_url(&server.url);
    let got = image_gen::make(&openai(api), "a red bicycle", Some("1024x1024"), &[])
        .await
        .unwrap();
    assert_eq!(got.bytes, png);
    assert_eq!((got.model, got.text_in, got.out), ("gpt-image-2", 12, 4160));
    let asked: Vec<String> = server
        .requests()
        .iter()
        .map(|r| r.body["model"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        asked,
        ["gpt-image-2.6-flare", "gpt-image-2.5-flare", "gpt-image-2"]
    );
    assert!(
        server
            .requests()
            .iter()
            .all(|r| r.path.ends_with("/images/generations"))
    );
    // From an image of the user's: the edits endpoint, the image whole in the body.
    let server = Server::start(vec![Reply::error(200, made)]).await;
    let api = ApiConfig::new("sk-test-openai-key-0123456789").with_base_url(&server.url);
    let start = alpaa_core::Img {
        mime: "image/png".into(),
        data: png.to_vec().into(),
    };
    let start = image_gen::prepare(start).await.expect("it fits");
    // Two images to start from: both in the body, in order.
    let got = image_gen::make(
        &openai(api),
        "the same bicycle, blue",
        None,
        &[start.clone(), start],
    )
    .await
    .unwrap();
    assert_eq!(got.bytes, png);
    let asked = &server.requests()[0];
    assert!(asked.path.ends_with("/images/edits"), "{}", asked.path);
    assert_eq!(
        asked.body["images"][0]["image_url"],
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        )
    );
    assert_eq!(asked.body["images"].as_array().map(Vec::len), Some(2));
    assert_eq!(asked.body["size"], "auto");
    // None of them the key's: never a refusal of the prompt, another connector may have one.
    let server = Server::start((0..5).map(|_| lacking()).collect()).await;
    let api = ApiConfig::new("sk-test-openai-key-0123456789").with_base_url(&server.url);
    let Err(none) = image_gen::make(&openai(api), "x", None, &[]).await else {
        panic!("no model");
    };
    assert!(
        none.lacking && !none.refused() && !none.passing(),
        "{none:?}"
    );
    let refused = Reply::error(
        400,
        json!({"error": {"message": "Your request was rejected as a result of our safety system.", "code": "moderation_blocked"}}),
    );
    let server = Server::start(vec![refused]).await;
    let api = ApiConfig::new("sk-test-openai-key-0123456789").with_base_url(&server.url);
    let Err(no) = image_gen::make(&openai(api), "x", None, &[]).await else {
        panic!("refused");
    };
    assert!(no.refused() && no.why.contains("safety system"), "{no:?}");
}

/// xAI through a server set up from its preset (docs.x.ai, images API reference, read
/// 2026-11-12): base64 asked for, a size said as a ratio, the server's key and own headers sent,
/// the cost its answer counts in ticks; an image to start from in `image.url`, to the edits
/// endpoint. A model the key lacks passes to the next.
#[tokio::test]
async fn xai_makes_an_image_in_its_own_fields() {
    let jpeg = [0xffu8, 0xd8, 0xff, 0xe0, 1, 2];
    let made = json!({"data": [{"b64_json": base64::engine::general_purpose::STANDARD.encode(jpeg), "mime_type": "image/jpeg"}],
        "usage": {"cost_in_usd_ticks": 400_000_000, "input_tokens": 9, "input_tokens_details": {"cached_tokens": 0, "image_tokens": 0, "text_tokens": 9}, "output_tokens": 0}});
    let lacking = Reply::error(
        404,
        json!({"code": "Some resource was not found", "error": "The model grok-imagine-image-2.0 does not exist or your team does not have access to it."}),
    );
    let server = Server::start(vec![lacking, Reply::error(200, made.clone())]).await;
    let route = Route {
        api: ApiConfig::new("xai-test-key-0123456789").with_base_url(&server.url),
        maker: Maker::of_preset("xai").unwrap(),
        headers: vec![("x-team".into(), "t1".into())],
    };
    let got = image_gen::make(&route, "a red bicycle", Some("1536x1024"), &[])
        .await
        .unwrap();
    assert_eq!(got.bytes, jpeg);
    assert_eq!((got.model, got.micros), ("grok-imagine-image", 40_000));
    let asked = &server.requests()[1];
    assert!(
        asked.path.ends_with("/images/generations"),
        "{}",
        asked.path
    );
    assert_eq!(asked.body["response_format"], "b64_json");
    assert_eq!(asked.body["aspect_ratio"], "3:2");
    assert!(asked.body.get("size").is_none(), "{}", asked.body);
    assert_eq!(asked.headers["x-team"], "t1");
    assert_eq!(
        asked.headers["authorization"],
        "Bearer xai-test-key-0123456789"
    );
    let server = Server::start(vec![
        Reply::error(200, made.clone()),
        Reply::error(200, made),
    ])
    .await;
    // A server whose user sets the authorization header: theirs alone goes.
    let route = Route {
        api: ApiConfig::new("xai-test-key-0123456789").with_base_url(&server.url),
        headers: vec![("Authorization".into(), "Bearer team".into())],
        ..route
    };
    let start = alpaa_core::Img {
        mime: "image/jpeg".into(),
        data: jpeg.to_vec().into(),
    };
    let start = image_gen::prepare(start).await.expect("it fits");
    image_gen::make(
        &route,
        "the same, in blue",
        None,
        std::slice::from_ref(&start),
    )
    .await
    .unwrap();
    let asked = &server.requests()[0];
    assert!(asked.path.ends_with("/images/edits"), "{}", asked.path);
    let auth = asked.names.iter().filter(|n| *n == "authorization").count();
    assert_eq!(
        (auth, asked.headers["authorization"].as_str()),
        (1, "Bearer team")
    );
    assert!(
        asked.body["image"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/jpeg;base64,")
    );
    assert_eq!(asked.body["aspect_ratio"], "auto");
    // Two: as references, in `images`.
    image_gen::make(&route, "both", None, &[start.clone(), start])
        .await
        .unwrap();
    let asked = &server.requests()[1];
    assert_eq!(asked.body["images"].as_array().map(Vec::len), Some(2));
    assert!(asked.body.get("image").is_none());
}

/// Gemini through its OpenAI compatibility (aistudio.google.com, read 2026-11-12): base64 asked
/// for, no size sent (its values are named nowhere), the image priced as the page lists it, the
/// answer telling no tokens. A key it refuses (a 400, its errors in a list) is no refusal of the
/// prompt: another connector is asked, and its words are read from the list.
#[tokio::test]
async fn gemini_makes_an_image_priced_by_its_page() {
    let png = [0x89u8, b'P', b'N', b'G', 9];
    let made = json!({"created": 1, "data": [{"b64_json": base64::engine::general_purpose::STANDARD.encode(png)}]});
    let server = Server::start(vec![Reply::error(200, made)]).await;
    let route = Route {
        api: ApiConfig::new("AIza-test-key-0123456789").with_base_url(&server.url),
        maker: Maker::of_preset("google").unwrap(),
        headers: Vec::new(),
    };
    let got = image_gen::make(&route, "a red bicycle", Some("1024x1024"), &[])
        .await
        .unwrap();
    assert_eq!(got.bytes, png);
    assert_eq!(
        (got.model, got.out, got.micros),
        ("gemini-nano-banana-2.1", 0, 33_600)
    );
    let asked = &server.requests()[0];
    assert_eq!(asked.body["response_format"], "b64_json");
    assert!(asked.body.get("size").is_none(), "{}", asked.body);
    let bad_key = Reply::error(
        400,
        json!([{"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT"}}]),
    );
    let server = Server::start(vec![bad_key]).await;
    let route = Route {
        api: ApiConfig::new("AIza-test-key-0123456789").with_base_url(&server.url),
        ..route
    };
    let Err(no) = image_gen::make(&route, "x", None, &[]).await else {
        panic!("a bad key");
    };
    assert!(!no.refused() && !no.passing(), "{no:?}");
    assert!(no.why.contains("API key not valid"), "{no:?}");
}
