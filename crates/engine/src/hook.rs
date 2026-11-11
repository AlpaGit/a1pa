//! Long shell commands repaired, for Claude Code on Windows (docs/CONNECTORS.md §6.10).
//!
//! Its Bash tool breaks a command of more than about 4 KB on its way to Git Bash (measured: no
//! failure under 4 KB in 5 218 heredocs, 60 in 62 over 8 KB, the same command passing
//! `bash -n`). a1pa passes it a `PreToolUse` hook on `Bash` (`--settings`, never in the user's
//! own settings), which runs this as a1pa's own binary (`ARG`): a command past `LONG` bytes is
//! written to a file of the call's folder (`DIR_VAR`, removed when the call ends) and replaced
//! by `. '<file>'`, read by the same shell, so `cd` and variables act as before. The input goes
//! back whole, as Claude Code wants it (`updatedInput` replaces it).
//!
//! Only where the mode lets every command go (`bypassPermissions`, Full access): elsewhere the
//! user, a rule or a classifier judges the command itself, and must see it, not a file's name.
//! The command then goes as it is.

use std::io::{Read, Write};
use std::path::Path;

use serde_json::{Value, json};

/// The first argument that makes a1pa's binary this hook.
pub const ARG: &str = alpaa_connectors::HOOK_ARG;
/// The folder the hook writes long commands to, set by the connector for each call.
pub const DIR_VAR: &str = alpaa_connectors::HOOK_DIR;
/// The bytes from which a command goes through a file.
pub const LONG: usize = 3 * 1024;

/// Runs the hook: Claude Code's input on stdin, our answer on stdout (nothing: no change).
/// Always succeeds: a hook that fails would stop a command the user wanted.
pub fn main() -> i32 {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return 0;
    }
    let Ok(input) = serde_json::from_str::<Value>(&input) else {
        return 0;
    };
    let Some(dir) = std::env::var_os(DIR_VAR) else {
        return 0;
    };
    if let Some(out) = answer(&input, Path::new(&dir)) {
        let _ = writeln!(std::io::stdout(), "{out}");
    }
    0
}

/// Claude Code's `PreToolUse` input answered: the command moved to a file when it is long and
/// the mode lets it go; None leaves the call as it is.
pub fn answer(input: &Value, dir: &Path) -> Option<Value> {
    if input["tool_name"] != "Bash" || input["permission_mode"] != "bypassPermissions" {
        return None;
    }
    let command = input["tool_input"]["command"].as_str()?;
    if command.len() <= LONG {
        return None;
    }
    std::fs::create_dir_all(dir).ok()?;
    let name = format!(
        "{}-{}.sh",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let file = dir.join(name);
    std::fs::write(&file, command).ok()?;
    // The shell reads Windows paths with forward slashes; a quote in it is closed and reopened.
    let path = file
        .display()
        .to_string()
        .replace('\\', "/")
        .replace('\'', r"'\''");
    // Copied: the input goes back whole, with its command replaced.
    let mut updated = input["tool_input"].clone();
    updated["command"] = json!(format!(". '{path}'"));
    Some(json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "updatedInput": updated,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(mode: &str, command: &str) -> Value {
        json!({
            "session_id": "s",
            "hook_event_name": "PreToolUse",
            "permission_mode": mode,
            "tool_name": "Bash",
            "tool_input": {
                "command": command,
                "description": "Write the file",
                "timeout": 60000,
                "run_in_background": false,
            },
        })
    }

    #[test]
    fn a_long_command_goes_through_a_file_and_the_input_comes_back_whole() {
        let dir = tempfile::tempdir().unwrap();
        let long = format!("cat > a.txt <<'EOF'\n{}\nEOF", "it's here\\n ".repeat(400));
        let out = answer(&input("bypassPermissions", &long), dir.path()).unwrap();
        let updated = &out["hookSpecificOutput"]["updatedInput"];
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        assert_eq!(updated["description"], "Write the file");
        assert_eq!(updated["timeout"], 60000);
        assert_eq!(updated["run_in_background"], false);
        let command = updated["command"].as_str().unwrap();
        let path = command
            .strip_prefix(". '")
            .unwrap()
            .strip_suffix('\'')
            .unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), long);
        assert!(
            out["hookSpecificOutput"]
                .get("permissionDecision")
                .is_none()
        );
    }

    #[test]
    fn a_short_command_another_tool_or_a_mode_that_asks_stays_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let long = "x".repeat(LONG + 1);
        assert!(answer(&input("bypassPermissions", "ls -la"), dir.path()).is_none());
        assert!(answer(&input("default", &long), dir.path()).is_none());
        assert!(answer(&input("acceptEdits", &long), dir.path()).is_none());
        let mut other = input("bypassPermissions", &long);
        other["tool_name"] = json!("PowerShell");
        assert!(answer(&other, dir.path()).is_none());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
