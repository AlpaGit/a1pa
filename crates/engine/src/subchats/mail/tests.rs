use std::sync::Arc;

use super::*;
use crate::config::Paths;
use crate::{Engine, Options};

fn engine() -> (tokio::runtime::Runtime, tempfile::TempDir, Engine) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    (rt, dir, e)
}

fn places(e: &Engine, id: &str) -> Vec<Option<u64>> {
    e.inner
        .convs
        .lock()
        .get(id)
        .unwrap()
        .mail
        .iter()
        .map(|m| m.at)
        .collect()
}

/// A conversation opened while a delivery of this run logs its mail (it found the conversation
/// open first): the place that delivery wrote is left to it, never given back to be delivered a
/// second time nor taken out before the journal holds it for good (its own wait does it); the
/// look at what an earlier run left comes once it ends.
#[test]
fn an_opening_during_a_delivery_leaves_its_mail_to_it() {
    let (rt, _dir, e) = engine();
    let id = e.create().id;
    let inner = Arc::clone(&e.inner);
    rt.block_on(async move {
        let chat = inner.chat(&id).await.unwrap();
        // An earlier run's report, logged before it stopped, still in the meta.
        chat.logged(|mem| mem.push(vec![NewMsg::new(Kind::Work, "[Old] report")]))
            .unwrap();
        let mail = |at, text: &str| Mail {
            at: Some(at),
            text: text.into(),
            from: None,
        };
        inner
            .convs
            .lock()
            .update(&id, |m| m.mail.push(mail(0, "[Old] report")));
        // The delivery under way: its mail placed at the journal's end, not logged yet.
        inner.subchats.delivering.lock().insert(id.clone(), false);
        let at = chat.mem.count();
        inner
            .convs
            .lock()
            .update(&id, |m| m.mail.push(mail(at, "[Child] report")));
        recover(&inner, &chat);
        assert_eq!(places(&e, &id), [Some(0), Some(at)]);
        // It logs its mail, then ends: the look takes the earlier run's out, and leaves the
        // delivery's to its wait for the flush.
        chat.logged(|mem| mem.push(vec![NewMsg::new(Kind::Work, "[Child] report")]))
            .unwrap();
        delivered(&inner, &id, Some(at));
        assert_eq!(places(&e, &id), [Some(at)]);
        assert!(!inner.subchats.delivering.lock().contains_key(&id));
    });
}
