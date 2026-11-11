//! Review comments on a diff, sent to an agent: sent in one message the model reads whole, the
//! recipient's draft untouched; a conversation in the trash takes none, and a file that cannot
//! be kept sends nothing.

use crate::common;
use std::path::PathBuf;
use std::time::Duration;

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::feedback::{Comment, Side, Unsent};
use common::*;

fn comment(n: u32, path: &str, from: u32, body: &str) -> Comment {
    Comment {
        n,
        root: PathBuf::from("D:/proj"),
        path: path.into(),
        part: None,
        side: Side::New,
        from,
        to: from,
        body: body.into(),
        passage: format!("@@ -1,2 +1,2 @@\n> 1  {from} +let a = 2;\n"),
    }
}

/// Sent, the comments reach the model in one message with their files, lines, words and
/// passages, while the recipient's own draft stays as typed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn comments_go_in_one_message_and_leave_the_draft_alone() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(ok("Je regarde."));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, fake.clone())],
    );
    let meta = engine.create();
    let draft = [
        comment(1, "src/b.rs", 9, "Pas ici."),
        comment(2, "src/a.rs", 3, "Renomme."),
    ];
    engine.set_draft(&meta.id, "mon brouillon".into());
    let (back, sent) = engine
        .send_feedback(
            &meta.id,
            &meta.id,
            draft.to_vec(),
            Vec::new(),
            "Commentaires de revue.md".into(),
        )
        .await;
    assert_eq!((back.as_slice(), sent), (draft.as_slice(), Ok(())));
    until(&mut rx, Duration::from_secs(15), idle).await;
    let text = turn_text(&fake.turn_asks()[0]);
    assert!(text.contains("Commentaires de revue.md"), "{text}");
    // Files in their order, the passage fenced.
    let (a, b) = (
        text.find("## src/a.rs, line 3").unwrap(),
        text.find("## src/b.rs, line 9").unwrap(),
    );
    assert!(a < b, "{text}");
    assert!(
        text.contains("Renomme.") && text.contains("```diff\n@@ -1,2 +1,2 @@"),
        "{text}"
    );
    let now = engine.conversations();
    let m = now.iter().find(|m| m.id == meta.id).unwrap();
    assert_eq!(m.draft, "mon brouillon");
}

/// A conversation in the trash takes no comment, and nothing is sent; nor is a draft with none.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_chat_in_the_trash_takes_no_comment() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(ok("Oui."));
    let (engine, _rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, fake.clone())],
    );
    let meta = engine.create();
    engine.trash(&meta.id);
    let one = vec![comment(1, "a.rs", 1, "x")];
    let (back, sent) = engine
        .send_feedback("x", &meta.id, one, Vec::new(), "r.md".into())
        .await;
    assert_eq!((back.len(), sent), (1, Err(Unsent::Gone)));
    let (_, sent) = engine
        .send_feedback("x", "nowhere", Vec::new(), Vec::new(), "r.md".into())
        .await;
    assert_eq!(sent, Err(Unsent::Empty));
    assert!(fake.turn_asks().is_empty());
}

/// A file of the comments that cannot be written (the store's folder is a file): nothing sent,
/// the comments given back.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn comments_whose_file_cannot_be_kept_stay() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(ok("Oui."));
    let (engine, _rx) = engine(
        dir.path(),
        vec![("a", ConnectorKind::AnthropicApi, fake.clone())],
    );
    let meta = engine.create();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::remove_dir_all(data.join("files")).ok();
    std::fs::write(data.join("files"), b"not a folder").unwrap();
    let one = vec![comment(1, "a.rs", 1, "x")];
    let (back, sent) = engine
        .send_feedback("x", &meta.id, one, Vec::new(), "r.md".into())
        .await;
    assert_eq!((back.len(), sent), (1, Err(Unsent::Unkept)));
    assert!(fake.turn_asks().is_empty());
}
