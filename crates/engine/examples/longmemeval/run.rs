//! One question, end to end: its haystack imported as one chat, its summaries built by the
//! compactor, then for each reader the question asked as a turn on that memory (Smart-Compact),
//! the same question asked with the whole haystack in the prompt (the official full-history
//! baseline), and both answers graded by the judge with the official prompt. The question's lines
//! go to the results together, once it is done.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Kind, Pick};
use alpaa_engine::conversations::Out;
use alpaa_engine::import::What;
use alpaa_engine::{Engine, Root, Snapshot};
use alpaa_memory::store::Store;
use serde_json::{Value, json};

use crate::count::Ledger;
use crate::direct;
use crate::question::{Export, Question, evidence, placed, write_export};
use crate::watch::{Conv, Watch};
use crate::{Setup, Started, start, windows};

/// How long a build or a turn may take, usage limits waited out included.
const LONGEST: Duration = Duration::from_secs(12 * 3600);
/// How long the import of one chat may take.
const IMPORT: Duration = Duration::from_secs(600);
/// What a turn logs after it went idle is waited for this long.
const SETTLE: Duration = Duration::from_secs(2);

pub struct Reader {
    /// What the results call it (`sonnet`).
    pub name: String,
    pub pick: Pick,
}

/// What a question wrote: its lines, and whether every answer was a real one.
pub struct Done {
    pub lines: Vec<Value>,
    pub all_valid: bool,
}

pub fn run(setup: &Setup, q: &Question) -> Result<(), String> {
    let root = setup.runs.join(&q.question_id);
    if root.exists() {
        std::fs::remove_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    }
    let data = root.join("data");
    std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
    alpaa_engine::logs::install(&data, false);
    let export_dir = root.join("export");
    std::fs::create_dir_all(&export_dir).map_err(|e| e.to_string())?;
    let export_path = export_dir.join("conversations.json");
    let export = write_export(q, &export_path)?;
    let ledger = Arc::new(Ledger::default());

    let id = import(&root, &ledger, export_path)?;
    let dir = data.join("conversations").join(&id);
    check_import(&dir, q, &export)?;
    // An import's summaries start at the first message written in it, and that turn does not
    // wait for them (docs/MEMORY.md §9): the bench builds them first, as in a chat imported a
    // while ago, so its import's mark goes.
    unmark_import(&dir.join("meta.json"))?;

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
    let offer = crate::offer(&engine)?;
    let readers = crate::readers(&setup.readers, &offer)?;
    let judge = crate::judge_pick(&setup.judge, &offer)?;
    let done = ask_all(
        q, &engine, &watch, &rt, &provider, &ledger, &readers, &judge, &id, &export, &root,
    );
    let done = match done {
        Ok(d) => d,
        Err(e) => {
            engine.shutdown();
            return Err(e);
        }
    };
    let mut out = Results::open(&setup.results)?;
    out.write_all(&done.lines)?;
    std::fs::write(
        root.join("log.txt"),
        alpaa_engine::logs::recent().join("\n"),
    )
    .map_err(|e| e.to_string())?;
    engine.shutdown();
    if done.all_valid {
        Ok(())
    } else {
        Err(format!(
            "{}: an answer is no answer (see its line)",
            q.question_id
        ))
    }
}

/// The import, as the app runs it: a Claude export of one chat. Answers its conversation's id.
fn import(root: &Path, ledger: &Arc<Ledger>, export_path: PathBuf) -> Result<String, String> {
    // Its events are held till it goes (nothing reads them).
    let Started {
        engine,
        events: _events,
        ..
    } = start(root, ledger)?;
    let before = engine.import_view().last;
    engine.import(What::File(export_path));
    let started = Instant::now();
    let outcome = loop {
        std::thread::sleep(Duration::from_millis(200));
        let v = engine.import_view();
        if v.running.is_none() && v.queued.is_empty() && v.last != before {
            break v.last.ok_or("the import ended with no outcome")?;
        }
        if started.elapsed() > IMPORT {
            engine.shutdown();
            return Err("the import took too long".into());
        }
    };
    engine.shutdown();
    if let Some(p) = &outcome.problem {
        return Err(format!("import: {p:?}"));
    }
    // Copied: the id outlives the outcome.
    outcome
        .created
        .first()
        .cloned()
        .ok_or_else(|| "the import made nothing".into())
}

/// The conversation holds the note, then each message of the haystack at the id the bench gave
/// it: the evidence's ids are right.
fn check_import(dir: &Path, q: &Question, export: &Export) -> Result<(), String> {
    let (mut store, _, _) = Store::open(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let checked = check_store(&store, q, export);
    // Let go before the engine opens the conversation.
    store.close();
    checked
}

fn check_store(store: &Store, q: &Question, export: &Export) -> Result<(), String> {
    if store.logged() != export.count {
        return Err(format!(
            "{} messages logged, {} expected",
            store.logged(),
            export.count
        ));
    }
    let first = store.message(0).map_err(|e| e.to_string())?;
    if first.is_none_or(|r| r.kind != Kind::Note) {
        return Err("the import opens with no note".into());
    }
    for (id, content, _) in placed(q, export) {
        let r = store
            .message(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("no message {id}"))?;
        if !content.starts_with(&r.text) || r.text.is_empty() {
            return Err(format!("message {id} is not the haystack's"));
        }
    }
    Ok(())
}

/// The meta without its import's mark (`src`): the conversation opens as one of the user's own,
/// its imported messages still imported (built in the background, side 1).
fn unmark_import(meta: &Path) -> Result<(), String> {
    let bytes = std::fs::read(meta).map_err(|e| format!("{}: {e}", meta.display()))?;
    let mut v: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if let Value::Object(o) = &mut v {
        o.remove("src");
    }
    let bytes = serde_json::to_vec(&v).map_err(|e| e.to_string())?;
    std::fs::write(meta, bytes).map_err(|e| format!("{}: {e}", meta.display()))
}

/// The summaries built, then every reader asked on both arms and graded.
#[allow(clippy::too_many_arguments)]
fn ask_all(
    q: &Question,
    engine: &Engine,
    watch: &Watch,
    rt: &tokio::runtime::Runtime,
    provider: &Arc<dyn alpaa_core::Provider>,
    ledger: &Ledger,
    readers: &[Reader],
    judge: &Pick,
    id: &str,
    export: &Export,
    root: &Path,
) -> Result<Done, String> {
    let windows_start = windows(engine);
    ledger.set_phase("build");
    let built_at = Instant::now();
    engine.open(id);
    let snap = wait_built(engine, id, export.count)?;
    let build_ms = built_at.elapsed().as_millis() as u64;
    let build = ledger.of("build");
    let count = snap.count;
    let lines = save_view(&root.join("view.json"), &snap)?;
    // Allocated: each evidence message with the view line holding it, kept with the results.
    let covering: Vec<Value> = evidence(q, export)
        .iter()
        .map(|&e| {
            let line = lines
                .iter()
                .find(|(first, n, _)| *first <= e && e < first + n);
            json!({ "id": e, "line": line.map(|(f, n, _)| format!("{f}+{n}")) })
        })
        .collect();
    println!(
        "{}: built {} messages in {:.1} min ({} lines, {} bytes in the view)",
        q.question_id,
        count,
        build_ms as f64 / 60_000.0,
        snap.view.len(),
        snap.view_bytes
    );
    let windows_built = windows(engine);

    // Allocated: the question's lines, written together at its end.
    let mut out = Vec::with_capacity(2 * readers.len() + 1);
    let mut all_valid = true;
    for r in readers {
        let smart = smart_turn(engine, watch, ledger, q, r, id, count)?;

        // Allocated: the phase's name, a few bytes.
        let phase = format!("full:{}", r.name);
        ledger.set_phase(&phase);
        let full = rt.block_on(direct::ask(provider, &r.pick, &q.full_prompt));
        let full_fig = ledger.of(&phase);

        ledger.set_phase("judge");
        let (judged_smart, ls) = judge_answer(rt, provider, judge, q, &smart.answer);
        let full_text = if full.ok { full.text.as_str() } else { "" };
        let (judged_full, lf) = judge_answer(rt, provider, judge, q, full_text);
        all_valid &= ls.is_some() && lf.is_some();
        println!(
            "{} {}: smart {} ({:.0} s), full {} ({:.0} s)",
            q.question_id,
            r.name,
            say(ls),
            smart.ms as f64 / 1000.0,
            say(lf),
            full.ms as f64 / 1000.0
        );
        // Allocated: the answers' lines, written once.
        let base = |arm: &str| {
            json!({
                "kind": "answer", "question_id": q.question_id, "question_type": q.question_type,
                "abstention": q.abstention, "reader": r.name, "model": r.pick.model,
                "effort": r.pick.effort, "arm": arm,
            })
        };
        out.push(smart.line(base("smart"), ls, judged_smart));
        let mut f = base("full");
        merge(
            &mut f,
            json!({
                "hypothesis": full.text, "label": lf, "judge": judged_full, "ms": full.ms,
                "figures": full_fig, "call": { "ok": full.ok, "tries": full.tries,
                    "failures": full.failures, "waited_ms": full.waited_ms },
            }),
        );
        out.push(f);
    }
    let windows_end = windows(engine);
    // Allocated: the readers as the line names them.
    let named: Vec<Value> = readers
        .iter()
        .map(|r| json!({ "name": r.name, "pick": r.pick }))
        .collect();
    out.push(json!({
        "kind": "question", "question_id": q.question_id, "question_type": q.question_type,
        "abstention": q.abstention, "conversation": id, "messages": count,
        "view_lines": snap.view.len(), "view_bytes": snap.view_bytes,
        "seen_lines": snap.seen_lines, "seen_bytes": snap.seen_bytes,
        "evidence": covering, "build_ms": build_ms, "build": build,
        "judge": ledger.of("judge"), "valid": all_valid,
        "windows": { "start": windows_start, "built": windows_built, "end": windows_end },
        "readers": named, "judge_pick": judge,
    }));
    Ok(Done {
        lines: out,
        all_valid,
    })
}

/// What the Smart-Compact arm of one reader did.
pub struct Smart {
    pub answer: String,
    pub replies: Vec<String>,
    pub trace: Value,
    pub ms: u64,
    pub figures: std::collections::BTreeMap<String, crate::count::Figures>,
    pub branch: String,
}

impl Smart {
    /// Its answer's line: `base` (who and what) with its answer, its grade and its figures.
    pub fn line(
        self,
        mut base: Value,
        label: Option<bool>,
        judged: Option<direct::Direct>,
    ) -> Value {
        merge(
            &mut base,
            json!({
                "hypothesis": self.answer, "replies": self.replies, "label": label,
                "judge": judged, "ms": self.ms, "figures": self.figures, "turn": self.trace,
                "branch": self.branch,
            }),
        );
        base
    }
}

/// The question as a turn of reader `r` on a branch cut at the chat's end (`count`): each reader
/// sees the same view.
pub fn smart_turn(
    engine: &Engine,
    watch: &Watch,
    ledger: &Ledger,
    q: &Question,
    r: &Reader,
    id: &str,
    count: u64,
) -> Result<Smart, String> {
    // Allocated: the phase's name, a few bytes.
    let phase = format!("smart:{}", r.name);
    ledger.set_phase(&phase);
    let t0 = Instant::now();
    // Copied: the branch's message and pick are its own.
    let branch = engine
        .branch_edit_to(
            id,
            count,
            Out::text(q.smart_message.clone()),
            r.pick.clone(),
        )
        .ok_or("no branch")?;
    if !watch.wait_turn(&branch.id, LONGEST) {
        return Err(format!("{}: the turn did not end", r.name));
    }
    std::thread::sleep(SETTLE);
    let turn = watch.read(&branch.id, |c| c.map(|c| turn_of(c, count)));
    let (answer, replies, trace) = turn.ok_or("the turn left no trace")?;
    // Its own messages need no summary here.
    engine.set_compact(&branch.id, Some(false));
    Ok(Smart {
        answer,
        replies,
        trace,
        ms: t0.elapsed().as_millis() as u64,
        figures: ledger.of(&phase),
        branch: branch.id,
    })
}

/// `answer` graded by the judge with the question's official prompt; no grade for no answer, or
/// for a judge that did not answer.
pub fn judge_answer(
    rt: &tokio::runtime::Runtime,
    provider: &Arc<dyn alpaa_core::Provider>,
    judge: &Pick,
    q: &Question,
    answer: &str,
) -> (Option<direct::Direct>, Option<bool>) {
    if answer.trim().is_empty() {
        return (None, None);
    }
    let judged = rt.block_on(direct::ask(provider, judge, &q.judge_prompt(answer)));
    let label = judged.ok.then(|| direct::label(&judged.text));
    (Some(judged), label)
}

pub fn say(l: Option<bool>) -> &'static str {
    match l {
        Some(true) => "yes",
        Some(false) => "no",
        None => "no answer",
    }
}

/// What a turn of a branch cut at `count` did: its final reply (the last of a1pa's messages,
/// its pages joined), every reply, and its tool steps, states and failures.
fn turn_of(c: &Conv, count: u64) -> (String, Vec<String>, Value) {
    let after: Vec<&Root> = c.logged.iter().filter(|m| m.i >= count).collect();
    // Allocated: each of a1pa's messages, its pages joined (a few, read once).
    let mut replies: Vec<String> = Vec::new();
    let mut open = false;
    for m in after.iter().filter(|m| m.kind == Kind::Agent) {
        match replies.last_mut() {
            Some(last) if open => last.push_str(&m.text),
            _ => replies.push(m.text.clone()),
        }
        open = m.more;
    }
    // Allocated: the trace, written once with the results.
    let tools: Vec<&str> = after
        .iter()
        .filter(|m| m.kind == Kind::Tool)
        .map(|m| m.text.as_str())
        .collect();
    let echoes: Vec<usize> = after
        .iter()
        .filter(|m| m.kind == Kind::Echo)
        .map(|m| m.text.len())
        .collect();
    let states: Vec<Value> = c
        .states
        .iter()
        .map(|(at, s)| json!([at, serde_json::to_value(s).unwrap_or(Value::Null)]))
        .collect();
    let failures: Vec<Value> = c
        .failures
        .iter()
        .map(|f| json!({ "kind": format!("{:?}", f.kind), "text": f.text }))
        .collect();
    // Copied: the final reply is kept apart from the list of them.
    let answer = replies.last().cloned().unwrap_or_default();
    let trace = json!({ "tools": tools, "echo_bytes": echoes, "states": states,
        "failures": failures });
    (answer, replies, trace)
}

fn merge(into: &mut Value, more: Value) {
    if let (Value::Object(a), Value::Object(b)) = (into, more) {
        a.extend(b);
    }
}

/// Waits until every node is built and the view holds only built lines.
pub fn wait_built(engine: &Engine, id: &str, count: u64) -> Result<Snapshot, String> {
    let start = Instant::now();
    let mut said = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let Some(s) = engine.snapshot(id) else {
            if start.elapsed() > Duration::from_secs(120) {
                return Err("the conversation never opened".into());
            }
            continue;
        };
        if s.count != count {
            return Err(format!("{} messages, {count} expected", s.count));
        }
        let whole = s.view.iter().all(|l| l.text.is_some());
        if s.building == 0 && s.waiting == 0 && s.unsaved == 0 && whole {
            return Ok(s);
        }
        if said.elapsed() > Duration::from_secs(60) {
            said = Instant::now();
            println!(
                "  building: {} running, {} waiting, view {} lines, {} bytes, {:.1} min",
                s.building,
                s.waiting,
                s.view.len(),
                s.view_bytes,
                start.elapsed().as_secs_f64() / 60.0
            );
        }
        if start.elapsed() > LONGEST {
            return Err("the build took too long".into());
        }
    }
}

/// The view's lines (first message, messages covered, text), written for the miss analysis.
fn save_view(path: &Path, snap: &Snapshot) -> Result<Vec<(u64, u64, String)>, String> {
    // Copied: the analysis reads the lines after the engine is gone (a view, about 100 KB).
    let lines: Vec<(u64, u64, String)> = snap
        .view
        .iter()
        .map(|l| {
            let text = l.text.clone().unwrap_or_default();
            (l.part.first(), 1u64 << l.part.l, text)
        })
        .collect();
    // Allocated: the file's lines, written once.
    let v: Vec<Value> = lines
        .iter()
        .map(|(f, n, t)| json!({ "id": f, "n": n, "text": t }))
        .collect();
    let bytes = serde_json::to_vec(&v).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())?;
    Ok(lines)
}

/// The results file, a JSON line per answer and per question, appended.
pub struct Results {
    file: std::fs::File,
}

impl Results {
    pub fn open(path: &Path) -> Result<Results, String> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Results { file })
    }

    /// The lines in one write: a question's are all there, or none.
    pub fn write_all(&mut self, lines: &[Value]) -> Result<(), String> {
        use std::io::Write;
        // Allocated: the lines, joined for the one write.
        let mut bytes = Vec::new();
        for v in lines {
            bytes.extend(serde_json::to_vec(v).map_err(|e| e.to_string())?);
            bytes.push(b'\n');
        }
        self.file.write_all(&bytes).map_err(|e| e.to_string())
    }
}
