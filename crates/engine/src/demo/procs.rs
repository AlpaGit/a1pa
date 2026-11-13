//! The `processes` scenario: the conversations of `chat`, two of them with processes their
//! agents started (a CLI, a dev server under it, a build), and the machine's memory almost full:
//! the agents' processes page and the line under the composer, the same on every machine.

use crate::Engine;
use crate::machine::{Machine, Proc, Ran};

/// One process as the page shows it: its id, its parent, its name, its memory in MiB, its share
/// of a processor (None: the first look at it).
fn proc(pid: u32, parent: u32, name: &str, mib: u64, cpu: Option<u32>) -> Proc {
    Proc {
        pid,
        parent,
        // Owned: a demo's rows, made once at start.
        name: name.into(),
        memory: mib * 1024 * 1024,
        cpu,
    }
}

pub(super) fn seed(engine: &Engine) {
    // Copied: the ids of the two newest conversations, the pretended machine keeps them.
    let ids: Vec<String> = engine
        .conversations()
        .iter()
        .filter(|m| m.trashed.is_none())
        .take(2)
        .map(|m| m.id.clone())
        .collect();
    let [first, second] = ids.as_slice() else {
        return;
    };
    crate::machine::pretend(Machine {
        conversations: vec![
            Ran {
                id: first.clone(),
                procs: vec![
                    proc(8412, 7120, "claude.exe", 412, Some(3)),
                    proc(9020, 8412, "bash.exe", 6, Some(0)),
                    proc(9188, 9020, "node.exe", 286, Some(12)),
                    proc(9204, 9188, "esbuild.exe", 48, Some(1)),
                    proc(9310, 8412, "cargo.exe", 22, Some(0)),
                    proc(9342, 9310, "rustc.exe", 1_840, Some(187)),
                ],
            },
            Ran {
                id: second.clone(),
                procs: vec![
                    proc(10_244, 7120, "codex.exe", 96, None),
                    proc(10_301, 10_244, "python.exe", 1_210, Some(64)),
                ],
            },
        ],
        load: Some(94),
    });
}
