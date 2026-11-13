//! The words that say which lines of the keys file are left out, and why.

use super::Why;
use crate::strings as s;

/// The calm line that says what was left out (the lines and why, or the whole file when it is
/// not text); None when nothing was.
pub(super) fn left_out_line(lines: &[(usize, Why)], unread: bool) -> Option<String> {
    /// The line numbers a line says at most, the others counted.
    const SAID: usize = 6;
    if unread {
        return Some(s::keys_unread().to_string());
    }
    Some(match lines {
        [] => return None,
        [(line, why)] => s::keys_left_out_one()
            .replace("{line}", &line.to_string())
            .replace("{why}", &said(why)),
        [rest @ .., last] if lines.len() <= SAID => {
            // Built once per change of the file: the numbers as a sentence says them.
            let rest: Vec<String> = rest.iter().map(|(n, _)| n.to_string()).collect();
            let listed = s::also_and()
                .replace("{a}", &rest.join(", "))
                .replace("{b}", &last.0.to_string());
            s::keys_left_out().replace("{lines}", &listed)
        }
        _ => {
            // Built once per change of the file: the first numbers, the others counted.
            let first: Vec<String> = lines[..SAID].iter().map(|(n, _)| n.to_string()).collect();
            let listed = s::keys_and_more()
                .replace("{lines}", &first.join(", "))
                .replace("{n}", &(lines.len() - SAID).to_string());
            s::keys_left_out().replace("{lines}", &listed)
        }
    })
}

/// Why a line is left out, in words.
fn said(why: &Why) -> String {
    match why {
        Why::Shape => s::keys_why_shape().to_string(),
        Why::Key(key) => s::keys_why_key().replace("{key}", key),
        Why::Action(action) => s::keys_why_action().replace("{action}", action),
    }
}
