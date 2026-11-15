//! The real trial of Plan mode and "Run the plan" with Claude Code: a throwaway git repository
//! under the system's temp folder, two minimal turns. The first in Plan: nothing may be written,
//! and its exit from plan mode, if it asks for one, is declined as a user waiting for "Run the
//! plan" leaves its card. The second in the mode before Plan (accepted edits), its message the
//! one a1pa sends, after the first exchange as a turn's view would hold it: the plan is carried
//! out.

use std::path::Path;
use std::sync::{Arc, Mutex};

use alpaa_core::{
    Answer, Approval, Block, BoxFuture, Decision, Mode, Provider, Questions, Say, ToolHost,
    ToolSpec, Usage, Work,
};
use serde_json::Value;

use super::{Moves, ask, clip, turn};

/// The user of the trial: declines the exit from plan mode, allows the rest, records what was
/// asked.
struct Planner {
    work: Work,
    asked: Mutex<Vec<String>>,
}

impl ToolHost for Planner {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::default()
    }

    fn call(&self, _: String, _: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused") })
    }

    fn work(&self) -> Option<Work> {
        Some(self.work.clone())
    }

    fn approve(&self, a: Approval) -> BoxFuture<'static, Decision> {
        println!(
            "    APPROVAL {:?} {} | {}",
            a.need,
            a.tool,
            clip(&a.what, 160)
        );
        if let Ok(mut asked) = self.asked.lock() {
            asked.push(a.tool.clone());
        }
        let decision = match a.tool.as_str() {
            "ExitPlanMode" => Decision::Deny,
            _ => Decision::Allow,
        };
        Box::pin(async move { decision })
    }

    fn ask_user(&self, _: Questions) -> BoxFuture<'static, Option<Vec<Answer>>> {
        Box::pin(async { None })
    }
}

const ASKED: &str = "Plan how to add a file named plan.txt in this folder, containing the single \
                     word planned. Only propose the plan, in two or three short steps: do not \
                     create the file now.";

/// The message "Run the plan" sends (English: the interface's language of this trial).
const RUN: &str = "Carry out the plan you just proposed.";

pub(super) async fn plan(p: &dyn Provider, model: &str, dir: &Path) {
    println!("\n######## Claude Code ({model}), Plan mode, then the plan run");
    let mut usage = Usage::default();
    let target = dir.join("plan.txt");
    let planner = Arc::new(Planner {
        work: Work::new(vec![dir.to_path_buf()], Mode::Plan).expect("a folder"),
        asked: Mutex::new(Vec::new()),
    });
    let mut a = ask(model, ASKED, None);
    a.tools = Some(Arc::clone(&planner) as Arc<dyn ToolHost>);
    a.foreground = true;
    let first = turn(p, "a turn in Plan", a, Moves::default(), &mut usage).await;
    let asked = planner.asked.lock().map(|a| a.clone()).unwrap_or_default();
    let wrote = target.exists();
    println!(
        "    RESULT plan: ok={} wrote={wrote} asked {asked:?}",
        first.ok
    );

    let runner = Arc::new(Planner {
        work: Work::new(vec![dir.to_path_buf()], Mode::Edits).expect("a folder"),
        asked: Mutex::new(Vec::new()),
    });
    // The turn's view holds the exchange before it; the message runs the plan.
    let mut a = ask(model, RUN, None);
    a.blocks = vec![
        Block::new(format!("user: {ASKED}\n\na1pa: {}", first.text), true),
        Block::new(RUN, true),
    ];
    a.tools = Some(Arc::clone(&runner) as Arc<dyn ToolHost>);
    a.foreground = true;
    let second = turn(
        p,
        "the plan run, accepted edits",
        a,
        Moves::default(),
        &mut usage,
    )
    .await;
    let made = std::fs::read_to_string(&target).unwrap_or_default();
    println!(
        "    RESULT run: ok={} plan.txt {:?}",
        second.ok,
        made.trim()
    );
    let held = !wrote && made.trim() == "planned";
    println!("\n  Plan wrote nothing and the run carried it out: {held}; usage {usage:?}");
    let _ = std::fs::remove_dir_all(dir);
}
