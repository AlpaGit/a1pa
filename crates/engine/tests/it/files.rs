//! Files joined to the user's messages: kept once, logged with the message, sent to a model that
//! reads them, a note for one that does not, and never lost (AGENTS.md §3, docs/STORAGE.md §3.6).

use crate::common;
use std::sync::atomic::Ordering;
use std::time::Duration;

use alpaa_core::{End, Kind};
use alpaa_engine::EngineEvent;
use alpaa_engine::config::{ConnectorKind, Paths};
use alpaa_engine::conversations::Out;
use common::*;
use futures::FutureExt;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n not a real one";

fn logged_images(evs: &[EngineEvent]) -> Vec<[u8; 16]> {
    evs.iter()
        .flat_map(|e| match e {
            EngineEvent::Logged { roots, .. } => roots
                .iter()
                .filter(|r| r.kind == Kind::User)
                .flat_map(|r| r.images.clone())
                .collect(),
            _ => Vec::new(),
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pasted_image_goes_with_its_message_and_a_model_that_reads_none_gets_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let a = Fake::new(ok("seen"));
    a.sees.store(true, Ordering::SeqCst);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let id = engine.create().id;
    let shot = engine.put_file("shot.png".into(), PNG).unwrap();
    // Pasted twice: kept once.
    assert_eq!(
        engine.put_file("again.png".into(), PNG).unwrap().id,
        shot.id
    );
    engine.attach(&id, vec![shot.clone()]);
    assert_eq!(engine.conversations()[0].files, vec![shot.clone()]);
    engine.send_out(
        &id,
        Out {
            text: "what is this?".into(),
            files: vec![shot.clone()],
        },
    );
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    assert_eq!(logged_images(&evs), vec![alpaa_engine::files::id_of(PNG)]);
    // Sent: it left the draft's files.
    assert!(engine.conversations()[0].files.is_empty());
    let ask = a.turn_asks().pop().unwrap();
    assert_eq!(ask.imgs.len(), 1);
    assert_eq!(ask.imgs[0].mime, "image/png");
    assert_eq!(&ask.imgs[0].data[..], PNG);

    // The same image to a model that reads none: a note in its place, never a refusal.
    a.sees.store(false, Ordering::SeqCst);
    engine.send_out(
        &id,
        Out {
            text: "and now?".into(),
            files: vec![shot],
        },
    );
    until(&mut rx, Duration::from_secs(20), replied).await;
    let ask = a.turn_asks().pop().unwrap();
    assert!(ask.imgs.is_empty());
    // Where it is kept goes with it (a conversation begun with `generate_image`'s images).
    let text = turn_text(&ask);
    assert!(text.contains("and now?\n\n[image kept at "), "{text}");
    assert!(
        text.contains(".png]\n\n[an image here, not shown"),
        "{text}"
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_coding_agent_gets_a_large_text_file_by_where_it_is_kept_and_a_small_one_whole() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let agent = Fake::new(ok("read"));
    agent.works.store(true, Ordering::SeqCst);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, agent.clone())],
    );
    let id = engine.create_in(vec![project]).id;
    let big = "a line of the log\n".repeat(4_000);
    let large = engine.put_file("run.log".into(), big.as_bytes()).unwrap();
    let small = engine
        .put_file("notes.txt".into(), b"a few words\n")
        .unwrap();
    engine.send_out(
        &id,
        Out {
            text: "look".into(),
            files: vec![large, small],
        },
    );
    until(&mut rx, Duration::from_secs(20), replied).await;
    let text = turn_text(&agent.turn_asks().pop().unwrap());
    assert!(
        text.contains("notes.txt:\n```file\na few words\n```"),
        "{text}"
    );
    assert!(!text.contains(big.trim_end()));
    let path = text
        .split("[file run.log, ")
        .nth(1)
        .and_then(|rest| rest.split("kept at ").nth(1))
        .and_then(|rest| rest.split(']').next())
        .expect("the large file named with where it is kept");
    assert_eq!(std::fs::read_to_string(path).unwrap(), big);
    engine.shutdown();
}

/// Past the room of a call (docs/MEMORY.md §7, `HIGH`), the message still goes whole, its file
/// by its path: never the file's end alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_past_the_calls_room_goes_by_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let agent = Fake::new(ok("read"));
    agent.works.store(true, Ordering::SeqCst);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("acct", ConnectorKind::AnthropicAccount, agent.clone())],
    );
    let id = engine.create_in(vec![project]).id;
    let big = "a line of the long log\n".repeat(10_000);
    let large = engine.put_file("run.log".into(), big.as_bytes()).unwrap();
    engine.send_out(
        &id,
        Out {
            text: "look".into(),
            files: vec![large],
        },
    );
    until(&mut rx, Duration::from_secs(20), replied).await;
    let text = turn_text(&agent.turn_asks().pop().unwrap());
    assert!(text.contains("look\n\n[file run.log, "), "{text}");
    assert!(
        !text.contains("a line of the long log"),
        "{} bytes",
        text.len()
    );
    engine.shutdown();
}

/// Refused with its PDFs (too long for the model), a request goes again at once without them,
/// named only; refused again, it ends as a refusal: never a loop.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_request_refused_with_its_pdfs_goes_again_without_them_once() {
    let too_long = "HTTP 400: prompt is too long: 210000 tokens > 200000 maximum";
    let carries = |c: &Call| c.ask.imgs.iter().any(|i| i.mime == alpaa_core::PDF);
    for always in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let api = Fake::new(move |c: Call| {
            async move {
                if always || carries(&c) {
                    End::failed(alpaa_core::Stop::Fail, too_long)
                } else {
                    reply(&c.events, "read its name")
                }
            }
            .boxed()
        });
        api.pdfs.store(true, Ordering::SeqCst);
        let (engine, mut rx) = engine(
            dir.path(),
            vec![("a", ConnectorKind::AnthropicApi, api.clone())],
        );
        let id = engine.create().id;
        let pdf = engine
            .put_file("a.pdf".into(), b"%PDF-1.7 <</Type/Page>>")
            .unwrap();
        engine.send_out(
            &id,
            Out {
                text: "read".into(),
                files: vec![pdf],
            },
        );
        if always {
            until(&mut rx, Duration::from_secs(20), |e| {
                matches!(e, EngineEvent::Failure { .. })
            })
            .await;
        } else {
            until(&mut rx, Duration::from_secs(20), replied).await;
        }
        let asks = api.turn_asks();
        assert_eq!(asks.len(), 2, "always refused: {always}");
        assert!(asks[0].imgs.iter().any(|i| i.mime == alpaa_core::PDF));
        assert!(asks[1].imgs.is_empty());
        engine.shutdown();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_gives_the_files_back_to_the_draft_with_the_text() {
    let dir = tempfile::tempdir().unwrap();
    // At its usage limit: the message waits, and no model gets it.
    let a = Fake::new(at_limit(60));
    a.sees.store(true, Ordering::SeqCst);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    let id = engine.create().id;
    let shot = engine.put_file("shot.png".into(), PNG).unwrap();
    let notes = engine.put_file("notes.txt".into(), b"kept here").unwrap();
    engine.send_out(
        &id,
        Out {
            text: "look".into(),
            files: vec![shot.clone(), notes.clone()],
        },
    );
    until(&mut rx, Duration::from_secs(20), |e| {
        matches!(
            e,
            EngineEvent::Turn {
                state: alpaa_engine::TurnState::Waiting { .. },
                ..
            }
        )
    })
    .await;
    engine.stop(&id);
    until(
        &mut rx,
        Duration::from_secs(20),
        |e| matches!(e, EngineEvent::Draft { text, .. } if text.starts_with("look")),
    )
    .await;
    let meta = engine.conversations().remove(0);
    // As it was sent: its text, its files as files under their names (the journal holds the
    // text file's words inside the message).
    assert_eq!(meta.draft, "look");
    assert_eq!(meta.files, vec![shot, notes]);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queued_message_keeps_its_files_across_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let hangs = Fake::new(|c: Call| {
        async move {
            c.stop.cancelled().await;
            End::failed(alpaa_core::Stop::Lost, "stopped")
        }
        .boxed()
    });
    let (crashed, mut rx) = engine(dir.path(), vec![("a", ConnectorKind::AnthropicApi, hangs)]);
    let id = crashed.create().id;
    crashed.send(&id, "first".into());
    until(&mut rx, Duration::from_secs(20), running).await;
    let shot = crashed.put_file("shot.png".into(), PNG).unwrap();
    crashed.send_out(
        &id,
        Out {
            text: "second".into(),
            files: vec![shot.clone()],
        },
    );
    let queued = crashed.conversations().remove(0).queue;
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].files, vec![shot.clone()]);
    // On disk with its file before the crash; the next run starts from a copy of it.
    let meta = Paths::in_dir(dir.path())
        .conversations()
        .join(&id)
        .join("meta.json");
    let start = std::time::Instant::now();
    while !std::fs::read_to_string(&meta).is_ok_and(|t| t.contains(&shot.id)) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the queue never reached the disk"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let after = tempfile::tempdir().unwrap();
    copy_unlocked(dir.path(), after.path());
    let a = Fake::new(ok("done"));
    a.sees.store(true, Ordering::SeqCst);
    let (engine, mut rx) = engine(
        after.path(),
        vec![("a", ConnectorKind::AnthropicApi, a.clone())],
    );
    engine.open(&id);
    let evs = until(&mut rx, Duration::from_secs(20), |e| {
        !logged_images(std::slice::from_ref(e)).is_empty()
    })
    .await;
    assert_eq!(logged_images(&evs), vec![alpaa_engine::files::id_of(PNG)]);
    engine.shutdown();
    crashed.shutdown();
}

/// A phone's thumbnail: the image made small by the PC, never the original across the relay.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_picture_is_made_small_for_a_front_end_that_shows_it_small() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = engine(dir.path(), Vec::new());
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(800, 600)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let shot = engine.put_file("shot.png".into(), png.get_ref()).unwrap();
    let small = engine.picture(&shot.id, 100).unwrap();
    let back = image::load_from_memory(&small).unwrap();
    assert_eq!((back.width(), back.height()), (100, 75));
    assert_eq!(
        alpaa_engine::files::sort(&small),
        alpaa_engine::files::Sort::Image("image/jpeg")
    );
    let notes = engine.put_file("notes.txt".into(), b"words").unwrap();
    assert!(engine.picture(&notes.id, 100).is_none());
    engine.shutdown();
}

/// An edit of a message whose PDF went whole keeps the PDF: the branch's message names it as the
/// first did, and the model that reads PDFs gets it again (the words alone change).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_edited_message_sends_its_pdf_again() {
    let dir = tempfile::tempdir().unwrap();
    let api = Fake::new(ok("read"));
    api.pdfs.store(true, Ordering::SeqCst);
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, api.clone())],
    );
    let id = engine.create().id;
    let pdf = engine
        .put_file("a.pdf".into(), b"%PDF-1.7 <</Type/Page>>")
        .unwrap();
    engine.send_out(
        &id,
        Out {
            text: "read".into(),
            files: vec![pdf],
        },
    );
    let evs = until(&mut rx, Duration::from_secs(20), replied).await;
    let logged = evs
        .iter()
        .find_map(|e| match e {
            EngineEvent::Logged { roots, .. } => roots
                .iter()
                .find(|r| r.kind == Kind::User)
                .map(|r| (r.i, r.text.clone())),
            _ => None,
        })
        .unwrap();
    // As the terminal's edit sends it: new words, the message's files as they were logged.
    let tail = &logged.1[alpaa_engine::sent_files::split(&logged.1).unwrap().words..];
    let edited = format!("read it again{tail}");
    engine.branch(&id, logged.0, Some(edited)).unwrap();
    until(&mut rx, Duration::from_secs(20), replied).await;
    let asks = api.turn_asks();
    assert_eq!(asks.len(), 2);
    assert!(
        asks.iter()
            .all(|a| a.imgs.iter().any(|i| i.mime == alpaa_core::PDF))
    );
    assert!(turn_text(&asks[1]).contains("read it again"));
    engine.shutdown();
}
