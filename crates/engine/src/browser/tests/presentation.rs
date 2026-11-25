use super::*;
use crate::browser::interface::Command;

#[test]
fn tab_choices_start_from_preferences_and_relative_actions_share_the_current_value() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let port = endpoint(Arc::clone(&asked)).await;
        let dir = tempfile::tempdir().unwrap();
        let browser = Browser::new(dir.path(), Vec::new());
        browser
            .attach(port, "/devtools/browser/test")
            .await
            .unwrap();
        browser.preferences.write().set_zoom(1.5);
        browser
            .preferences
            .write()
            .set_text("appearance", "dark", "");
        let tabs = answer::Tabs::default();
        browser
            .command(
                &tabs,
                "chat",
                Command::Open {
                    url: "about:blank".into(),
                },
            )
            .await
            .unwrap();
        let initial = tabs.snapshot("chat");
        assert_eq!((initial[0].zoom, initial[0].appearance), (1.5, 2));
        // A second client sends relative commands without knowing the previous snapshot.
        let (left, right) = tokio::join!(
            browser.command(
                &tabs,
                "chat",
                Command::ZoomBy {
                    page: 1,
                    change: 0.25
                }
            ),
            browser.command(
                &tabs,
                "chat",
                Command::ZoomBy {
                    page: 1,
                    change: 0.25
                }
            )
        );
        left.unwrap();
        right.unwrap();
        browser
            .command(&tabs, "chat", Command::CycleAppearance { page: 1 })
            .await
            .unwrap();
        browser
            .command(
                &tabs,
                "chat",
                Command::Open {
                    url: "about:blank".into(),
                },
            )
            .await
            .unwrap();
        let shown = tabs.snapshot("chat");
        assert_eq!((shown[0].zoom, shown[0].appearance), (2., 0));
        assert_eq!((shown[1].zoom, shown[1].appearance), (1.5, 2));
        // Explicit commands from another client and resets use the same shared presentation.
        browser
            .command(
                &tabs,
                "chat",
                Command::Zoom {
                    page: 2,
                    factor: 1.75,
                },
            )
            .await
            .unwrap();
        browser
            .command(
                &tabs,
                "chat",
                Command::Appearance {
                    page: 2,
                    scheme: "light".into(),
                },
            )
            .await
            .unwrap();
        browser
            .command(
                &tabs,
                "chat",
                Command::ZoomBy {
                    page: 1,
                    change: 0.,
                },
            )
            .await
            .unwrap();
        let shown = tabs.snapshot("chat");
        assert_eq!((shown[0].zoom, shown[0].appearance), (1., 0));
        assert_eq!((shown[1].zoom, shown[1].appearance), (1.75, 1));
        assert!(
            browser
                .command(
                    &tabs,
                    "chat",
                    Command::Zoom {
                        page: 2,
                        factor: 4.75
                    }
                )
                .await
                .is_err()
        );
        assert_eq!(
            tabs.snapshot("chat")[1].zoom,
            1.75,
            "a rejected CDP command never becomes displayed state"
        );
        let asked = asked.lock();
        assert!(
            asked
                .iter()
                .any(|(session, method, params)| session.as_deref() == Some("S2")
                    && method == "Emulation.setPageScaleFactor"
                    && params["pageScaleFactor"] == 1.75)
        );
    });
}
