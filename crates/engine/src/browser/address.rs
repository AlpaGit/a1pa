//! The same address bar on every interface; search preferences are read by the engine.

pub(super) fn resolve(raw: &str, search: &str) -> String {
    let raw = raw.trim();
    let authority = raw.split(['/', '?', '#']).next().unwrap_or(raw);
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed
            .split_once(']')
            .map(|(host, _)| host)
            .unwrap_or(authority)
    } else {
        authority
            .split_once(':')
            .map_or(authority, |(host, _)| host)
    };
    let local = host
        .trim_end_matches('.')
        .rsplit('.')
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("localhost"))
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified());
    // Local hosts with ports must precede scheme detection: localhost:5173 is not a scheme.
    // Owned URL crosses the asynchronous command boundary; no configuration snapshot is copied.
    if local && !raw.chars().any(char::is_whitespace) {
        return format!("http://{raw}");
    }
    if host.contains('.')
        && authority
            .rsplit_once(':')
            .is_some_and(|(_, port)| port.parse::<u16>().is_ok())
    {
        return format!("https://{raw}");
    }
    let scheme = raw.split_once(':').map(|(head, _)| head).filter(|head| {
        head.starts_with(|c: char| c.is_ascii_alphabetic())
            && head
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
    });
    if scheme.is_some_and(|head| {
        raw.contains("://")
            || !raw.chars().any(char::is_whitespace)
            || matches!(
                head,
                "data" | "about" | "file" | "mailto" | "javascript" | "blob"
            )
    }) {
        return raw.to_owned();
    }
    if !raw.chars().any(char::is_whitespace) && raw.contains('.') {
        return format!("https://{raw}");
    }
    search.replace("%s", &super::interface::search_query(raw))
}

#[cfg(test)]
mod tests {
    use super::resolve;
    use crate::browser::{interface::Command, tests::endpoint::endpoint};
    use std::sync::Arc;

    #[test]
    fn local_ports_are_addresses_and_explicit_schemes_remain_intact() {
        for (input, expected) in [
            ("localhost:5173", "http://localhost:5173"),
            ("127.0.0.1:5173/path?q=1", "http://127.0.0.1:5173/path?q=1"),
            ("[::1]:8080", "http://[::1]:8080"),
            ("project.localhost:3000", "http://project.localhost:3000"),
            ("example.com/path", "https://example.com/path"),
            ("example.com:8443/path", "https://example.com:8443/path"),
            ("https://localhost:8443", "https://localhost:8443"),
            (
                "data:text/html,<p>local fixture</p>",
                "data:text/html,<p>local fixture</p>",
            ),
            ("two words", "https://search.invalid/?q=two%20words"),
            (
                "rust: lifetimes",
                "https://search.invalid/?q=rust%3A%20lifetimes",
            ),
        ] {
            assert_eq!(
                resolve(input, "https://search.invalid/?q=%s"),
                expected,
                "{input}"
            );
        }
    }

    #[tokio::test]
    async fn navigating_an_existing_tab_uses_the_current_search_preference() {
        crate::tests_without_disk_flush();
        let dir = tempfile::tempdir().unwrap();
        let engine = crate::plans::tests::engine(dir.path());
        engine.tests_without_search_index();
        let owner = engine.create().id;
        let asked = Arc::default();
        let port = endpoint(Arc::clone(&asked)).await;
        engine.inner.browser.attach(port, "/browser").await.unwrap();
        engine
            .browser_command(
                &owner,
                Command::Open {
                    url: "about:blank".into(),
                },
            )
            .await
            .unwrap();
        for search in [
            "https://first.invalid/?q=%s",
            "https://second.invalid/?q=%s",
        ] {
            engine.set_config(|config| config.browser.set_text("search", search, ""));
            engine
                .browser_command(
                    &owner,
                    Command::Navigate {
                        page: 1,
                        url: "two words".into(),
                    },
                )
                .await
                .unwrap();
        }
        let urls: Vec<_> = asked
            .lock()
            .iter()
            .filter(|(_, method, _)| method == "Page.navigate")
            .map(|(_, _, params)| params["url"].as_str().unwrap().to_owned())
            .collect();
        assert!(urls.ends_with(&[
            "https://first.invalid/?q=two%20words".to_owned(),
            "https://second.invalid/?q=two%20words".to_owned(),
        ]));
        engine.shutdown();
    }
}
