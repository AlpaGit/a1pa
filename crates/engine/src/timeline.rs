//! Bounded, read-only excerpts for the window's whole-conversation navigation rail.

use std::sync::Arc;

use crate::Engine;

/// A single journal page, cut to a preview before crossing to the UI thread.
pub struct Preview {
    pub text: String,
}

impl Engine {
    pub fn timeline_preview(
        &self,
        id: &str,
        at: u64,
    ) -> impl Future<Output = Option<Preview>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared runtime state and owned id outlive the UI callback; no history is copied.
        let (inner, id) = (Arc::clone(&self.inner), id.to_owned());
        self.inner.rt.spawn(async move {
            let preview = crate::search::read::with(&inner, &id, false, move |r| {
                let page = r.page(at).ok()??;
                // One bounded excerpt, not a retained copy of an entire message.
                let end = page
                    .text
                    .char_indices()
                    .nth(320)
                    .map_or(page.text.len(), |(i, _)| i);
                // The UI owns a short normalized excerpt; borrowing would retain the full page.
                let text = crate::words::plain(&page.text[..end]);
                Some(Preview { text })
            })
            .await
            .flatten();
            let _ = tx.send(preview);
        });
        async move { rx.await.ok().flatten() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_core::Kind;
    use alpaa_memory::NewMsg;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn previews_are_bounded_utf8_and_never_rewrite_the_journal() {
        let dir = tempfile::tempdir().unwrap();
        let (e, mut events) = Engine::start_on(
            tokio::runtime::Handle::current(),
            crate::Options {
                paths: crate::config::Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        crate::tests_without_disk_flush();
        e.tests_without_search_index();
        let id = e.create().id;
        let words = "é".repeat(500);
        e.seed(
            &id,
            vec![
                NewMsg::new(Kind::User, words.clone()),
                NewMsg::new(Kind::Agent, "Last reply"),
            ],
        );
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            while let Some(event) = events.recv().await {
                if matches!(event, crate::EngineEvent::Logged { id: ref logged, .. } if *logged == id) { return; }
            }
            panic!("waiting for seeded preview messages");
        }).await.expect("seeded preview messages must arrive");
        let preview = e.timeline_preview(&id, 0).await.unwrap();
        assert_eq!(preview.text, "é".repeat(320));
        assert_eq!(e.timeline_preview(&id, 1).await.unwrap().text, "Last reply");
        assert!(e.timeline_preview(&id, 2).await.is_none());
        assert_eq!(e.sent_text(&id, 0).await.unwrap(), words);
        e.shutdown();
    }
}
