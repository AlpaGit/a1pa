//! The agents' processes: the palette's dialog lists each conversation with a process its agents
//! started, as a tree with their memory and share of a processor; Enter stops the processes of
//! the conversation picked; the status line says the machine's memory only when almost full.

use alpaa_engine::lang::Lang;
use alpaa_engine::machine::{Machine, Proc, Ran};
use crossterm::event::KeyCode;

use super::{draw, has, in_lang, key, row_of, show};
use crate::app::Action;
use crate::app::tests::app;
use crate::port::Msg;

fn proc(pid: u32, parent: u32, name: &str, mib: u64, cpu: Option<u32>) -> Proc {
    Proc {
        pid,
        parent,
        name: name.into(),
        memory: mib * 1024 * 1024,
        cpu,
    }
}

#[test]
fn the_agents_processes_show_as_trees_and_stop_by_conversation() {
    for (l, title, load, count, keys) in [
        (
            Lang::Fr,
            "Processus des agents",
            "Mémoire de la machine utilisée à 94",
            "3 processus",
            "Entrée arrête",
        ),
        (
            Lang::En,
            "Agents' processes",
            "Machine memory 94% used",
            "3 processes",
            "Enter stops",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            let (first, second) = (a.list[0].id.clone(), a.list[1].id.clone());
            a.run(Action::Machine);
            assert!(a.port.calls.borrow().iter().any(|c| c == "machine"));
            a.handle(Msg::Machine(Some(Machine {
                conversations: vec![
                    Ran {
                        id: first.clone(),
                        procs: vec![
                            proc(20, 10, "node.exe", 286, Some(12)),
                            proc(10, 1, "claude.exe", 412, Some(3)),
                            proc(30, 20, "esbuild.exe", 48, None),
                        ],
                    },
                    Ran {
                        id: second.clone(),
                        procs: vec![proc(40, 1, "codex.exe", 96, None)],
                    },
                ],
                load: Some(94),
            })));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} agents' processes"), &lines);
                assert!(has(&lines, title));
                assert!(has(&lines, load));
                assert!(has(&lines, count));
                assert!(has(&lines, keys));
                // Each process under the one that started it, one step further in.
                let cli = row_of(&lines, "claude.exe").expect("the CLI");
                let node = row_of(&lines, "node.exe").expect("its child");
                let build = row_of(&lines, "esbuild.exe").expect("its grandchild");
                assert!(cli < node && node < build);
                let at = |row: usize, name: &str| lines[row].find(name).unwrap_or(0);
                assert!(at(cli, "claude") < at(node, "node"));
                assert!(at(node, "node") < at(build, "esbuild"));
                assert!(lines[node].contains("12"), "{}", lines[node]);
            }
            // The first conversation picked: Enter stops its processes, once however many times
            // it is pressed; its rows stay where they are until a read no longer has them.
            a.input(key(KeyCode::Enter));
            a.input(key(KeyCode::Enter));
            let ended = format!("end processes {first}");
            assert_eq!(
                a.port
                    .calls
                    .borrow()
                    .iter()
                    .filter(|c| **c == ended)
                    .count(),
                1
            );
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(row_of(&lines, "claude.exe").is_some(), "nothing moves");
            a.handle(Msg::Machine(Some(Machine {
                conversations: vec![Ran {
                    id: second.clone(),
                    procs: vec![proc(40, 1, "codex.exe", 96, None)],
                }],
                load: Some(94),
            })));
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(row_of(&lines, "claude.exe").is_none());
            assert!(row_of(&lines, "codex.exe").is_some());
            a.input(key(KeyCode::Esc));
            assert!(a.overlay.is_none());
            // The machine's memory almost full: on the status line, with where to look.
            a.handle(Msg::Load(Some(94)));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 memory almost full"), &lines);
            assert!(has(&lines, "94"), "the load said");
            a.handle(Msg::Load(Some(60)));
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(!has(&lines, "(60"), "nothing said below the mark");
        });
    }
}
