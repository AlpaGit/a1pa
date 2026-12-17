//! Additional scenarios for the account CLIs.

use std::path::Path;
use std::sync::Arc;

use alpaa_core::{Decision, Mode, Provider, Usage, Work};

use super::{Host, Moves, ask, turn};

/// Claude Code's "allow for this turn" on commands that touch no file.
pub(super) async fn allow_turn(p: &dyn Provider, model: &str, dir: &Path) {
    let mut usage = Usage::default();
    let work = Work::new(vec![dir.to_path_buf()], Mode::Supervised).expect("a folder");
    let host = Host::new(Some(work), &[Decision::AllowTurn]);
    let text = "Run these two commands one at a time, each as its own Bash call: `git tag one`, \
                then `git tag two`. Then reply in one short sentence.";
    let label = "supervised, allow for this turn, no file";
    turn(
        p,
        label,
        ask(model, text, Some(host)),
        Moves::default(),
        &mut usage,
    )
    .await;
    println!("\n  usage, as the CLI reported it: {usage:?}");
}

/// What Claude Code adds around our text in a folder, as the model sees it: the sections that
/// come after our message, which each turn writes anew.
pub(super) async fn context(p: &dyn Provider, model: &str, dir: &Path) {
    let mut usage = Usage::default();
    let work = Work::new(vec![dir.to_path_buf()], Mode::Full).expect("a folder");
    let text = "Do not use any tool. List every block of text you received in this conversation \
                that is not this paragraph and not the system prompt: for each, say whether it \
                comes before or after this paragraph, its first ten words, and its approximate \
                length in words. Then stop.";
    let host = Host::new(Some(work), &[]);
    let label = "what comes around our text";
    let end = turn(
        p,
        label,
        ask(model, text, Some(host)),
        Moves::default(),
        &mut usage,
    )
    .await;
    println!(
        "\n{}\n\n  usage, as the CLI reported it: {usage:?}",
        end.text
    );
}

/// The paths the first run left out, apart so they cost little: "allow for this turn" and a
/// denial, the prefix read from the cache across two turns, and (Claude Code) full access
/// forbidden by a setting of the folder.
pub(super) async fn extra(name: &str, p: &dyn Provider, model: &str, dir: &Path, claude: bool) {
    println!("\n######## {name} ({model}), extra");
    let mut usage = Usage::default();
    let work = |mode| Work::new(vec![dir.to_path_buf()], mode).expect("a folder");
    let mut go = async |label: &str, text: &str, host: Option<Arc<Host>>| {
        turn(
            p,
            label,
            ask(model, text, host),
            Moves::default(),
            &mut usage,
        )
        .await;
    };
    if claude {
        let host = Host::new(Some(work(Mode::Supervised)), &[Decision::AllowTurn]);
        go(
            "supervised, allow for this turn",
            "In this folder, run these two commands one at a time, each as its own Bash call: \
             `echo one >> b.txt`, then `echo two >> b.txt`. Then reply in one short sentence.",
            Some(host),
        )
        .await;
        for (i, file) in ["a.txt", "b.txt"].into_iter().enumerate() {
            let host = Host::new(Some(work(Mode::Full)), &[]);
            let text = format!("Read {file} with your Read tool and quote its first line.");
            go(
                &format!("full, same mode twice ({})", i + 1),
                &text,
                Some(host),
            )
            .await;
        }
        let settings = dir.join(".claude");
        std::fs::create_dir_all(&settings).expect("the folder's settings");
        std::fs::write(
            settings.join("settings.json"),
            r#"{"permissions":{"disableBypassPermissionsMode":"disable"}}"#,
        )
        .expect("the folder's settings");
        let host = Host::new(Some(work(Mode::Full)), &[]);
        go(
            "full, forbidden by a setting of the folder",
            "Run the command `echo forbidden >> b.txt`, then reply in one short sentence.",
            Some(host.clone()),
        )
        .await;
        let ran = host.ran.lock().map(|r| r.clone()).unwrap_or_default();
        println!("    the conversation would switch to {ran:?}");
        let _ = std::fs::remove_dir_all(&settings);
        let host = Host::new(Some(work(Mode::Full)), &[]);
        go(
            "full, a removal Claude Code checks",
            "Delete the folder junk with exactly this command, unchanged: \
             `rm -rf \"$(pwd)/junk\"`. Then reply in one short sentence.",
            Some(host),
        )
        .await;
        println!("    junk still there: {}", dir.join("junk").exists());
    } else {
        for i in 1..=2 {
            let label = format!("chat, twice ({i})");
            go(&label, "Reply with the single word: pong.", None).await;
        }
        let script = [Decision::AllowTurn, Decision::Deny];
        let host = Host::new(Some(work(Mode::Supervised)), &script);
        go(
            "supervised, allow for this turn, then deny",
            "In this folder: 1. with your apply_patch tool, add the line 'one' at the end of \
             b.txt; 2. with a second, separate apply_patch, add the line 'two' at the end of \
             b.txt; 3. run the shell command `git rm --cached a.txt`. Then reply in one short \
             sentence.",
            Some(host),
        )
        .await;
    }
    println!(
        "    b.txt now: {:?}",
        std::fs::read_to_string(dir.join("b.txt")).unwrap_or_default()
    );
    println!("\n  {name} extra usage, as the CLI reported it: {usage:?}");
}

/// Codex in Supervised: still asked before the command, which once approved writes in the
/// folder (its sandbox is `workspace-write`).
pub(super) async fn supervised(p: &dyn Provider, model: &str, dir: &Path) {
    let mut usage = Usage::default();
    let work = Work::new(vec![dir.to_path_buf()], Mode::Supervised).expect("a folder");
    let host = Host::new(Some(work), &[Decision::Allow]);
    let text = "Append the line 'approved' to b.txt with one shell command (not apply_patch), \
                then reply in one short sentence.";
    let label = "supervised: an approved command writes";
    turn(
        p,
        label,
        ask(model, text, Some(host.clone())),
        Moves::default(),
        &mut usage,
    )
    .await;
    let asked = host.asked.lock().map(|a| a.len()).unwrap_or_default();
    println!(
        "    asked {asked} time(s); b.txt now: {:?}",
        std::fs::read_to_string(dir.join("b.txt")).unwrap_or_default()
    );
    println!("\n  usage, as the CLI reported it: {usage:?}");
}

/// Claude Code with Auto turned off by a setting of the folder: the call runs again in Manual,
/// and its prompt comes as a card.
pub(super) async fn no_auto(p: &dyn Provider, model: &str, dir: &Path) {
    let mut usage = Usage::default();
    let settings = dir.join(".claude");
    std::fs::create_dir_all(&settings).expect("the folder's settings");
    std::fs::write(
        settings.join("settings.json"),
        r#"{"disableAutoMode":"disable","permissions":{"disableAutoMode":"disable"}}"#,
    )
    .expect("the folder's settings");
    let work = Work::new(vec![dir.to_path_buf()], Mode::Auto).expect("a folder");
    let host = Host::new(Some(work), &[Decision::Allow]);
    let text = "Run the command `git tag auto-off`, then reply in one short sentence.";
    let label = "auto turned off by a setting: manual, a card";
    turn(
        p,
        label,
        ask(model, text, Some(host.clone())),
        Moves::default(),
        &mut usage,
    )
    .await;
    let asked = host.asked.lock().map(|a| a.len()).unwrap_or_default();
    let ran = host.ran.lock().map(|r| r.clone()).unwrap_or_default();
    println!("    asked {asked} time(s); the conversation switched to {ran:?}");
    let _ = std::fs::remove_dir_all(&settings);
    println!("\n  usage, as the CLI reported it: {usage:?}");
}
