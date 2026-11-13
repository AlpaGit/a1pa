//! "Optimize the instructions" (`optimize`): the files kept, a large one split before the agent
//! starts, a conversation of its own in the same folders, and the files put back.

use crate::common;
use std::time::Duration;

use alpaa_core::Kind;
use alpaa_engine::EngineEvent;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::optimize::{Refused, SPLIT_AT};
use common::*;

/// A conversation in a folder with a large `AGENTS.md`: the action offers the account first,
/// keeps the files, splits the large one before the agent starts, and opens a conversation of
/// its own in the same folder whose message names the file and the docs split out. Putting the
/// files back brings them as they were (what the agent made in `docs/` goes), and the same
/// gesture brings the work back.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_instructions_are_kept_split_and_put_back() {
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let line = "- a rule that matters for every task here\n";
    let big = format!(
        "# Rules\n\n## Code\n\n{}\n## Decisions\n\n{}\n",
        line.repeat(1_000),
        line.repeat(300)
    );
    let agents = work.path().join("AGENTS.md");
    std::fs::write(&agents, &big).unwrap();
    let claude = Fake::new(ok("Done."));
    let (engine, mut rx) = engine(
        dir.path(),
        vec![
            ("key", ConnectorKind::AnthropicApi, Fake::new(ok("hi"))),
            ("claude", ConnectorKind::AnthropicAccount, claude.clone()),
            (
                "codex",
                ConnectorKind::ChatgptAccount,
                Fake::new(ok("Done.")),
            ),
        ],
    );
    let chat = engine.create_in(vec![work.path().to_path_buf()]);
    let offered = engine.instructions(&chat.id).await;
    assert_eq!(offered.files.len(), 1);
    assert!(offered.too_big().is_some_and(|f| f.rel == "AGENTS.md"));
    let agents_offered: Vec<&str> = offered
        .agents
        .iter()
        .map(|a| a.pick.connector.as_str())
        .collect();
    assert_eq!(
        agents_offered,
        ["claude", "codex"],
        "an API key writes no file"
    );
    assert!(!offered.kept);
    // The conversation's own connector goes first.
    let on_codex = engine.create_in(vec![work.path().to_path_buf()]);
    let codex = offered.agents[1].pick.clone();
    engine.set_pick(&on_codex.id, codex);
    let first = engine.instructions(&on_codex.id).await.agents[0]
        .pick
        .clone();
    assert_eq!(first.connector, "codex");
    assert!(
        offered.agents[0].label.ends_with(")"),
        "{}",
        offered.agents[0].label
    );

    let new = engine.optimize(&chat.id, None).await.unwrap();
    let seen = until(&mut rx, Duration::from_secs(20), idle).await;
    let asked = seen
        .iter()
        .find_map(|e| match e {
            EngineEvent::Logged { id, roots } if *id == new => roots
                .iter()
                .find(|r| r.kind == Kind::User)
                .map(|r| r.text.clone()),
            _ => None,
        })
        .expect("the work's message");
    assert!(asked.contains("instruction files: AGENTS.md."), "{asked}");
    assert!(asked.contains("docs/DECISIONS.md"), "{asked}");
    // The file as it was, joined at the end as files are, where the agent reads it to compare;
    // the model gets its place on this machine.
    let kept = asked
        .rsplit("[file AGENTS.md, ")
        .next()
        .and_then(|r| r.split("kept at files/").nth(1))
        .and_then(|r| r.split(".md]").next())
        .expect("the file as it was, joined");
    let store = dir.path().join("data").join("files");
    let before = store.join(format!("{kept}.md"));
    assert_eq!(std::fs::read_to_string(&before).unwrap(), big, "{asked}");
    let sent = claude.turn_asks();
    let turn = &sent.last().expect("the work's turn").blocks;
    let here = format!("{}{}{kept}.md", store.display(), std::path::MAIN_SEPARATOR);
    assert!(
        turn.iter().any(|b| b.text.contains(&here)),
        "the model reads {here}"
    );
    let meta = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == new)
        .unwrap();
    assert!(meta.title.ends_with("AGENTS.md"), "{}", meta.title);
    assert_eq!(meta.folders, chat.folders);
    assert_eq!(meta.pick.map(|p| p.connector).as_deref(), Some("claude"));
    // Only its journal went out: the rules every task needs stay, past the size.
    let split = std::fs::read_to_string(&agents).unwrap();
    assert!(split.contains(&line.repeat(1_000)));
    assert!(split.contains("[docs/DECISIONS.md](docs/DECISIONS.md)"));
    assert!(work.path().join("docs/DECISIONS.md").exists());

    // The agent's work: the file rewritten, a doc of its own.
    std::fs::write(&agents, "short rules").unwrap();
    std::fs::write(work.path().join("docs/RULES.md"), "moved").unwrap();
    // Written while the work ran (a slow machine never makes them someone else's change).
    let ran = std::time::UNIX_EPOCH + std::time::Duration::from_millis(meta.updated as u64);
    for p in [agents.clone(), work.path().join("docs/RULES.md")] {
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(ran).unwrap();
    }
    assert!(engine.instructions(&new).await.kept);
    let undone = engine.optimize_undo(&new).await.unwrap();
    assert!(undone.put >= 3 && undone.left == 0, "{undone:?}");
    assert_eq!(std::fs::read_to_string(&agents).unwrap(), big);
    assert!(!work.path().join("docs/DECISIONS.md").exists());
    assert!(!work.path().join("docs/RULES.md").exists());
    engine.optimize_undo(&new).await.unwrap();
    assert_eq!(std::fs::read_to_string(&agents).unwrap(), "short rules");
    assert!(work.path().join("docs/RULES.md").exists());
    // Optimized: offered again only once it has grown by a fifth since, whatever its size.
    let looked = engine.instructions(&chat.id).await;
    assert_eq!(looked.offered(), None);
    std::fs::write(&agents, line.repeat(2_000)).unwrap();
    let grown = engine.instructions(&chat.id).await;
    assert!(grown.offered().is_some_and(|f| f.rel == "AGENTS.md"));
    assert!(
        grown.files[0].bytes > SPLIT_AT && grown.too_big().is_none(),
        "by its growth only"
    );
    shut_down(engine).await;
}

/// Nothing starts without a folder, without an instruction file, or without a coding agent; no
/// conversation is made for nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_folder_file_or_agent_nothing_starts() {
    let dir = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (engine, _rx) = engine(
        dir.path(),
        vec![("key", ConnectorKind::AnthropicApi, Fake::new(ok("hi")))],
    );
    let plain = engine.create();
    assert_eq!(
        engine.optimize(&plain.id, None).await,
        Err(Refused::NoFolder)
    );
    let linked = engine.create_in(vec![work.path().to_path_buf()]);
    assert_eq!(
        engine.optimize(&linked.id, None).await,
        Err(Refused::NoFile)
    );
    std::fs::write(work.path().join("CLAUDE.md"), "rules").unwrap();
    assert_eq!(
        engine.optimize(&linked.id, None).await,
        Err(Refused::NoAgent)
    );
    assert_eq!(engine.conversations().len(), 2);
    assert_eq!(
        engine.optimize_undo(&linked.id).await,
        Err(Refused::NothingKept)
    );
    shut_down(engine).await;
}
