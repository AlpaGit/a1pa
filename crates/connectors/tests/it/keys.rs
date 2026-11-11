//! A key checked when the user gives it: one model list asked of a fake provider, its answer
//! read as taken, refused, out of credit or unsure, the key never in what is said.

use alpaa_connectors::{ApiConfig, KeyCheck, Protocol, check_key};
use serde_json::json;

use crate::common::{Reply, Server};

#[tokio::test]
async fn a_key_is_taken_refused_or_short_of_credit_as_the_provider_says() {
    let server = Server::start(vec![
        Reply::error(200, json!({"data": [{"id": "claude-opus-5-5"}]})),
        Reply::error(
            401,
            json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key sk-ant-wrong"}}),
        ),
        Reply::error(
            400,
            json!({"error": {"message": "Your credit balance is too low to access the API."}}),
        ),
        Reply::error(429, json!({"error": {"message": "Rate limit reached"}})),
        Reply::error(500, json!({"error": {"message": "Internal server error"}})),
    ])
    .await;
    let api = ApiConfig::new("sk-ant-wrong").with_base_url(&server.url);
    let check = || check_key(&api, Protocol::Messages, &[], None);
    assert_eq!(check().await, KeyCheck::Taken);
    let req = &server.requests()[0];
    assert_eq!(req.path, "/v1/models?limit=1000");
    assert_eq!(req.headers["x-api-key"], "sk-ant-wrong");
    assert_eq!(req.headers["anthropic-version"], "2023-06-01");

    match check().await {
        KeyCheck::Refused(why) => {
            assert!(why.contains("invalid x-api-key"), "{why}");
            assert!(!why.contains("sk-ant-wrong"), "the key never shows: {why}");
        }
        other => panic!("refused, not {other:?}"),
    }
    assert!(matches!(
        check().await,
        KeyCheck::NoCredit(why) if why.contains("credit balance")
    ));
    // A rate limit read the key: it is taken.
    assert_eq!(check().await, KeyCheck::Taken);
    assert!(matches!(
        check().await,
        KeyCheck::Unsure(why) if why.contains("500")
    ));
}

#[tokio::test]
async fn an_openai_key_goes_as_a_bearer_and_no_answer_is_unsure() {
    let server = Server::start(vec![Reply::error(200, json!({"data": []}))]).await;
    let api = ApiConfig::new("sk-proj-ok").with_base_url(&server.url);
    assert_eq!(
        check_key(&api, Protocol::Chat, &[], None).await,
        KeyCheck::Taken
    );
    let req = &server.requests()[0];
    assert_eq!(req.path, "/v1/models");
    assert_eq!(req.headers["authorization"], "Bearer sk-proj-ok");

    // A server that hangs up without a word: nothing is known of the key. (Accepted then
    // closed at once: a port nobody listens on can take seconds to refuse on some systems.)
    let mute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", mute.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((socket, _)) = mute.accept().await {
            drop(socket);
        }
    });
    let api = ApiConfig::new("sk-proj-ok").with_base_url(&url);
    assert!(matches!(
        check_key(&api, Protocol::Chat, &[], None).await,
        KeyCheck::Unsure(_)
    ));
}

#[tokio::test]
async fn a_bad_key_said_under_another_status_is_refused_and_a_restricted_one_taken() {
    let server = Server::start(vec![
        // A bad key answered by a 400 whose body is a list of errors.
        Reply::error(
            400,
            json!([{"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT"}}]),
        ),
        // A restricted key: refused the list only, it still generates.
        Reply::error(
            401,
            json!({"error": {"message": "You have insufficient permissions for this operation. Missing scopes: api.model.read."}}),
        ),
        Reply::error(200, json!({"data": {"label": "sk-or-v1-abc"}})),
    ])
    .await;
    let api = ApiConfig::new("AIza-wrong").with_base_url(&server.url);
    match check_key(&api, Protocol::Chat, &[], None).await {
        KeyCheck::Refused(why) => assert!(why.contains("API key not valid"), "{why}"),
        other => panic!("refused, not {other:?}"),
    }
    assert_eq!(
        check_key(&api, Protocol::Chat, &[], None).await,
        KeyCheck::Taken
    );
    // A service whose model list answers without a key is asked where the key is read.
    assert_eq!(
        check_key(&api, Protocol::Chat, &[], Some("/key")).await,
        KeyCheck::Taken
    );
    assert_eq!(server.requests()[2].path, "/v1/key");
}
