//! What the command line says without asking an engine: its help, and `ls` and `logs` read from
//! the data folder as it is (`alpaa_engine::command_line::offline`).

use std::io::Write;

use alpaa_engine::command_line::args::{Asked, Line};
use alpaa_engine::command_line::said;
use serde_json::json;

use super::{list, missing, out};

/// The whole help: the terminal's launch, the commands, and what they do from a person's shell
/// and from an agent's.
pub(super) fn help() -> String {
    // Allocated: the help said once.
    format!(
        "{}\n\n{}\n\n{}",
        crate::texts::help_screen(),
        said::usage(),
        said::help_notes()
    )
}

/// `ls` or `logs` with no engine to ask: the data folder read as it is.
pub(super) fn offline(paths: &alpaa_engine::config::Paths, line: Line) -> i32 {
    use alpaa_engine::command_line::offline;
    match line.asked {
        Asked::Debug => {
            tell!("{}", said::not_reached());
            1
        }
        Asked::Logs { id, tail } => match offline::tail(paths, &id, tail) {
            Some(read) => print_logs(&id, &read, line.json),
            None => missing(&id),
        },
        _ => list::print(offline::conversations(paths), list::at_rest, line.json),
    }
}

/// The messages `logs` read: one each (`id|kind: text`), or as a list in JSON.
pub(super) fn print_logs(id: &str, read: &[alpaa_engine::command_line::Logged], json: bool) -> i32 {
    if json {
        out(&json!({ "id": id, "messages": read }));
        return 0;
    }
    let mut stdout = std::io::stdout().lock();
    for m in read {
        let _ = writeln!(stdout, "{}|{}: {}", m.id, m.kind, m.text);
    }
    0
}
