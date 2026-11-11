//! The Smart-Compact arm alone, again, on a question's stored run: its conversation and its view
//! as the first run left them (nothing imported or built again, the view checked line for line),
//! each reader asked on a new branch cut at the chat's end and graded by the judge as before. Its
//! lines go to a results file of their own.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::count::Ledger;
use crate::question::Question;
use crate::run::{Results, judge_answer, say, smart_turn, wait_built};
use crate::watch::Watch;
use crate::{Setup, Started, start};

pub fn rerun(setup: &Setup, q: &Question, first: &Path, out: &Path) -> Result<(), String> {
    let root = setup.runs.join(&q.question_id);
    if !root.is_dir() {
        return Err(format!("{}: no stored run", root.display()));
    }
    let (id, count) = first_run(first, &q.question_id)?;
    let kept = std::fs::read(root.join("view.json")).map_err(|e| e.to_string())?;
    let kept: Vec<Value> = serde_json::from_slice(&kept).map_err(|e| e.to_string())?;
    alpaa_engine::logs::install(&root.join("data"), false);
    let ledger = Arc::new(Ledger::default());
    let Started {
        engine,
        events,
        provider,
    } = start(&root, &ledger)?;
    let watch = Watch::start(events);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let asked = (|| {
        let offer = crate::offer(&engine)?;
        let readers = crate::readers(&setup.readers, &offer)?;
        let judge = crate::judge_pick(&setup.judge, &offer)?;
        engine.open(&id);
        let snap = wait_built(&engine, &id, count)?;
        // The view the first run's readers saw, line for line: else this is no rerun.
        let same = snap.view.len() == kept.len()
            && snap.view.iter().zip(&kept).all(|(l, k)| {
                k["id"] == json!(l.part.first())
                    && k["n"] == json!(1u64 << l.part.l)
                    && k["text"].as_str() == l.text.as_deref()
            });
        if !same {
            return Err(format!("{}: the view is not the stored one", q.question_id));
        }
        // Allocated: the question's lines, written together at its end.
        let mut lines = Vec::with_capacity(readers.len() + 1);
        let mut all_valid = true;
        for r in &readers {
            let smart = smart_turn(&engine, &watch, &ledger, q, r, &id, count)?;
            ledger.set_phase("judge");
            let (judged, label) = judge_answer(&rt, &provider, &judge, q, &smart.answer);
            all_valid &= label.is_some();
            println!(
                "{} {}: smart {} ({:.0} s), rerun",
                q.question_id,
                r.name,
                say(label),
                smart.ms as f64 / 1000.0
            );
            // Allocated: the answer's line, written once.
            let base = json!({
                "kind": "answer", "question_id": q.question_id, "question_type": q.question_type,
                "abstention": q.abstention, "reader": r.name, "model": r.pick.model,
                "effort": r.pick.effort, "arm": "smart", "rerun": true,
            });
            lines.push(smart.line(base, label, judged));
        }
        lines.push(json!({
            "kind": "question", "question_id": q.question_id, "question_type": q.question_type,
            "abstention": q.abstention, "conversation": id, "messages": count, "rerun": true,
            "view_lines": snap.view.len(), "view_bytes": snap.view_bytes, "view_same": true,
            "judge": ledger.of("judge"), "valid": all_valid, "judge_pick": judge,
        }));
        Ok((lines, all_valid))
    })();
    let done = asked.and_then(|(lines, valid)| {
        Results::open(out)?.write_all(&lines)?;
        Ok(valid)
    });
    engine.shutdown();
    match done? {
        true => Ok(()),
        false => Err(format!(
            "{}: an answer is no answer (see its line)",
            q.question_id
        )),
    }
}

/// The conversation and its messages, as the first run's question line names them.
fn first_run(results: &Path, question: &str) -> Result<(String, u64), String> {
    let text = std::fs::read_to_string(results).map_err(|e| e.to_string())?;
    for line in text.lines() {
        let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if v["kind"] == "question" && v["question_id"] == question {
            let id = v["conversation"].as_str().ok_or("no conversation")?;
            let count = v["messages"].as_u64().ok_or("no message count")?;
            // Owned: the id outlives the results' text.
            return Ok((id.to_string(), count));
        }
    }
    Err(format!("{question}: not in the first run's results"))
}
