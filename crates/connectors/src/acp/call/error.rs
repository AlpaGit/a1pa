//! Error classification and a missing native session.

use super::*;

/// Whether an agent's words say the session asked for is not there.
pub(super) fn gone_words(why: &str) -> bool {
    // Owned lowercase text: repeated case-insensitive searches use one small buffer.
    let w = why.to_ascii_lowercase();
    w.contains("session")
        && (w.contains("not found") || w.contains("no such") || w.contains("unknown"))
}

/// How an error of the agent's ends the call: one that asks for a sign-in is the connector's,
/// else its words decide, else nothing tells.
pub(super) fn class_of(error: &Value, said: &str) -> Class {
    if error["code"].as_i64() == Some(AUTH_REQUIRED) {
        return Class::Auth;
    }
    classify::words(said).unwrap_or(Class::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_that_asks_for_a_sign_in_is_the_connectors() {
        let auth = json!({"code": -32000, "message": "Authentication required"});
        assert_eq!(class_of(&auth, "Authentication required"), Class::Auth);
        let other = json!({"code": -32603, "message": "socket hang up"});
        assert_eq!(class_of(&other, "socket hang up"), Class::Down);
    }
}
