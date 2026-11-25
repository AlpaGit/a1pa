//! A deterministic CDP peer records commands and emits page events.

use super::*;

/// What the endpoint was asked: each call's session and method.
pub(in crate::browser) type Asked = Arc<Mutex<Vec<(Option<String>, String, Value)>>>;

/// A browser's endpoint that answers each call as Chromium does, and keeps what it was asked.
pub(in crate::browser) async fn endpoint(asked: Asked) -> u16 {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let mut screencasting = false;
        let mut next_target = 0;
        while let Some(Ok(Message::Text(text))) = ws.next().await {
            let v: Value = serde_json::from_str(&text).unwrap();
            let (id, method) = (v["id"].clone(), v["method"].as_str().unwrap().to_string());
            let session = v["sessionId"].as_str().map(str::to_string);
            asked
                .lock()
                .push((session.clone(), method.clone(), v["params"].clone()));
            let expression = v["params"]["expression"].as_str().unwrap_or("");
            let value = match expression {
                "document.readyState" => json!("complete"),
                "document.title" => json!("Shop"),
                e if e.contains("querySelectorAll") => json!([["button", "Pay", 10.0, 20.0]]),
                _ => json!("Hello"),
            };
            let answer = match method.as_str() {
                "Emulation.setPageScaleFactor" if v["params"]["pageScaleFactor"] == 4.75 => {
                    ws.send(Message::text(
                        json!({"id":id,"error":{"message":"Simulated emulation failure"}})
                            .to_string(),
                    ))
                    .await
                    .unwrap();
                    continue;
                }
                "Storage.setCookies" if v["params"]["cookies"][0]["name"] == "invalid;name" => {
                    ws.send(Message::text(
                        json!({"id":id,"error":{"message":"Invalid cookie fields"}}).to_string(),
                    ))
                    .await
                    .unwrap();
                    continue;
                }
                "Storage.setCookies" => json!({}),
                "Target.createTarget" => {
                    next_target += 1;
                    json!({ "targetId": format!("T{next_target}") })
                }
                "Target.attachToTarget" => {
                    json!({ "sessionId": format!("S{}",v["params"]["targetId"].as_str().unwrap().trim_start_matches('T')) })
                }
                "Runtime.evaluate" => json!({ "result": { "type": "string", "value": value } }),
                "Page.captureScreenshot" => json!({ "data": "iVBORw0K" }),
                // A page of the user's beside a1pa's first one.
                "Target.getTargets" => json!({ "targetInfos": [
                    { "type": "page", "targetId": "U1" },
                    { "type": "page", "targetId": "T1" },
                ] }),
                "Page.getLayoutMetrics" => json!({"cssVisualViewport":{"pageX":0,"pageY":100}}),
                "Page.startScreenRecording" if screencasting => {
                    ws.send(Message::text(
                        json!({"id":id,"error":{"message":"Screencast is already active"}})
                            .to_string(),
                    ))
                    .await
                    .unwrap();
                    continue;
                }
                "Page.startScreenRecording" | "Page.stopScreenRecording" => {
                    json!({"stream":"recording"})
                }
                "Page.setInputVisualization" | "IO.close" => json!({}),
                "IO.read" => json!({"data":"AAAAJGZ0eXBpc29t", "base64Encoded":true,"eof":true}),
                "Page.getNavigationHistory" => {
                    json!({ "currentIndex": 0, "entries": [{ "id": 1, "url": "x" }] })
                }
                "Page.startScreencast" => {
                    screencasting = true;
                    let event = json!({"method":"Page.screencastFrame","sessionId":"S1","params":{
                        "data":"YWJj", "sessionId":7, "metadata":{"deviceWidth":800,"deviceHeight":600}
                    }});
                    ws.send(Message::text(event.to_string())).await.unwrap();
                    json!({})
                }
                // What a page says as it loads: heard only by a listener there before it goes.
                "Page.navigate" => {
                    for event in [
                        json!({ "method": "Runtime.consoleAPICalled", "sessionId": "S1", "params": { "type": "log", "args": [{ "type": "string", "value": "ready" }] } }),
                        json!({ "method": "Network.requestWillBeSent", "sessionId": "S1", "params": { "request": { "method": "GET", "url": "http://127.0.0.1:5173/" } } }),
                        json!({ "method": "Runtime.consoleAPICalled", "sessionId": "S9", "params": { "type": "log", "args": [{ "type": "string", "value": "another page" }] } }),
                    ] {
                        ws.send(Message::text(event.to_string())).await.unwrap();
                    }
                    json!({})
                }
                "Page.enable"
                | "Emulation.setFocusEmulationEnabled"
                | "Emulation.setPageScaleFactor"
                | "Emulation.setEmulatedMedia"
                | "Network.enable"
                | "Runtime.enable"
                | "Input.dispatchMouseEvent"
                | "Input.dispatchKeyEvent"
                | "Input.insertText"
                | "Target.closeTarget" => json!({}),
                "Page.stopScreencast" => {
                    screencasting = false;
                    json!({})
                }
                "Page.screencastFrameAck" => json!({}),
                _ => {
                    let error = json!({ "id": id, "error": { "code": -32601, "message": format!("'{method}' wasn't found") } });
                    ws.send(Message::text(error.to_string())).await.unwrap();
                    continue;
                }
            };
            if method == "Page.enable" {
                let event = json!({ "method": "Page.loadEventFired", "sessionId": "S1", "params": { "timestamp": 1.0 } });
                ws.send(Message::text(event.to_string())).await.unwrap();
            }
            let reply = json!({ "id": id, "result": answer });
            ws.send(Message::text(reply.to_string())).await.unwrap();
        }
    });
    port
}
