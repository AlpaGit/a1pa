//! The environment Claude Code is started with: nothing that would bill another way than the
//! account's subscription, the account's own config dir, and the settings that keep its prompt
//! the same from one turn to the next (docs/MEMORY.md §6, docs/CONNECTORS.md §6.7).

use std::ffi::{OsStr, OsString};
use std::path::Path;

/// What is taken out of Claude Code's environment, by name prefix (any case). Only what would
/// bill another way than the account's subscription, reach another provider, or sign in as
/// someone else than the account's config dir says; the rest stays, `CLAUDE_CODE_GIT_BASH_PATH`
/// first (Claude Code needs Git Bash on Windows), and proxies and certificates with it.
pub(crate) const STRIP: [&str; 8] = [
    // The Anthropic API's settings: keys and auth tokens, base URLs, model and header
    // overrides, the Bedrock, Vertex and Foundry endpoints.
    "ANTHROPIC_",
    // CLAUDE_CODE_USE_BEDROCK, _VERTEX, _FOUNDRY: another provider, billed apart.
    "CLAUDE_CODE_USE_",
    // CLAUDE_CODE_OAUTH_TOKEN and its kin: a login from the environment would stand in for
    // every account's own.
    "CLAUDE_CODE_OAUTH_",
    // DISABLE_PROMPT_CACHING and its per-model kin: every call would read its whole prompt
    // anew, using the plan up about ten times faster (docs/MEMORY.md §6).
    "DISABLE_PROMPT_CACHING",
    // The account is the config dir's, set apart.
    "CLAUDE_CONFIG_DIR",
    // A Claude Code session the app was started from (a terminal inside it): its marker, its
    // entry point and its link to an IDE would make this CLI act as a part of that session.
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SSE_PORT",
];

/// The environment of an account's Claude Code, from `vars` (the app's own): the account's
/// config dir, no IDE it would join (which one is open would change its tools from one turn to
/// the next), and cache entries of 5 minutes (docs/MEMORY.md §6: no entry of an hour, whose
/// writes cost twice; Claude Code would take an hour for a subscription, 5 minutes in overage).
/// One TTL known in advance is also what lets the view's mark go with Claude Code's: the API
/// refuses an entry of an hour after one of 5 minutes (`claude_session`).
///
/// No system message in the middle of the conversation (`-mid_conv_system`, added to the
/// user's own capability overrides): with it, Claude Code puts its context of the session (its
/// environment, deferred tools, MCP servers, agents, skills: about 10 000 tokens in a folder)
/// in a system message *after* our text, which each turn then writes anew, since our text ends
/// with the turn. Without it, the same context goes before our text, as reminders, and the
/// whole prefix up to the view's mark is read from the cache (measured: 47 % read before, 99 %
/// after, in a folder). Outside a coding conversation (`coding`), nor the claude.ai connectors.
///
/// On Windows, the shell of its coding agent (docs/CONNECTORS.md §6.10): Git Bash alone (its
/// PowerShell tool off) when the user keeps Bash and one is found, its PowerShell tool on when
/// the user picks PowerShell, else its own choice.
pub(crate) fn env(
    vars: impl Iterator<Item = (OsString, OsString)>,
    config_dir: &Path,
    coding: bool,
    shell: &super::Shell,
) -> Vec<(OsString, OsString)> {
    let vars: Vec<(OsString, OsString)> = vars.collect();
    let capabilities = capabilities(&vars);
    let mut set = vec![
        ("CLAUDE_CONFIG_DIR", config_dir.as_os_str()),
        ("CLAUDE_CODE_AUTO_CONNECT_IDE", OsStr::new("0")),
        // Before any other choice of Claude Code's (its settings, an agent's own TTL).
        ("FORCE_PROMPT_CACHING_5M", OsStr::new("1")),
        (CAPABILITIES, capabilities.as_os_str()),
        // Its MCP servers connected before the first request: else a slow one's tools come in
        // or not by chance, and the list of them, before our text, changes from one turn to the
        // next (seen live: a turn in three read only the system prompt and tools from the
        // cache). Half a second more at the start of a turn, measured.
        ("MCP_CONNECTION_NONBLOCKING", OsStr::new("false")),
        // A server of a1pa's conversations it starts offers it nothing (`OUTSIDE`).
        (super::INSIDE, OsStr::new("1")),
    ];
    if !coding {
        set.push(("ENABLE_CLAUDEAI_MCP_SERVERS", OsStr::new("false")));
    }
    if let Some(bash) = &shell.bash {
        set.push(("CLAUDE_CODE_USE_POWERSHELL_TOOL", OsStr::new("0")));
        set.push(("CLAUDE_CODE_GIT_BASH_PATH", bash.as_os_str()));
    } else if shell.powershell {
        set.push(("CLAUDE_CODE_USE_POWERSHELL_TOOL", OsStr::new("1")));
    }
    super::env_from(vars.into_iter(), &STRIP, &set)
}

/// Claude Code's overrides of its models' capabilities: `model=cap,-cap;…`, an entry without a
/// model holding for all.
const CAPABILITIES: &str = "CLAUDE_CODE_MODEL_CAPABILITIES";
const NO_MID_CONV_SYSTEM: &str = "-mid_conv_system";

/// The user's capability overrides, if any, then ours for every model.
fn capabilities(vars: &[(OsString, OsString)]) -> OsString {
    let theirs = vars
        .iter()
        .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(CAPABILITIES))
        .map(|(_, v)| v.to_string_lossy().trim().to_string())
        .filter(|v| !v.is_empty());
    match theirs {
        Some(v) => OsString::from(format!("{v};{NO_MID_CONV_SYSTEM}")),
        None => OsString::from(NO_MID_CONV_SYSTEM),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_other_providers_never_reach_the_cli() {
        let vars = [
            ("ANTHROPIC_API_KEY", "sk-ant-x"),
            ("anthropic_base_url", "http://proxy"),
            ("CLAUDE_CODE_USE_BEDROCK", "1"),
            ("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat"),
            ("DISABLE_PROMPT_CACHING", "1"),
            ("CLAUDE_CONFIG_DIR", "elsewhere"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_CODE_SSE_PORT", "1234"),
            ("CLAUDE_CODE_GIT_BASH_PATH", r"C:\Git\bin\bash.exe"),
            ("CLAUDE_CODE_MAX_OUTPUT_TOKENS", "64000"),
            ("HTTPS_PROXY", "http://proxy:8080"),
            ("PATH", "bin"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let got = env(
            vars.clone().into_iter(),
            Path::new("acct"),
            false,
            &Default::default(),
        );
        let names: Vec<String> = got
            .iter()
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "CLAUDE_CODE_GIT_BASH_PATH",
                "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
                "HTTPS_PROXY",
                "PATH",
                "CLAUDE_CONFIG_DIR",
                "CLAUDE_CODE_AUTO_CONNECT_IDE",
                "FORCE_PROMPT_CACHING_5M",
                "CLAUDE_CODE_MODEL_CAPABILITIES",
                "MCP_CONNECTION_NONBLOCKING",
                "A1PA_INSIDE",
                "ENABLE_CLAUDEAI_MCP_SERVERS"
            ]
        );
        assert!(
            got.iter()
                .any(|(k, v)| k == "CLAUDE_CONFIG_DIR" && v == "acct")
        );
        assert!(
            got.iter()
                .any(|(k, v)| k == "ENABLE_CLAUDEAI_MCP_SERVERS" && v == "false"),
            "the claude.ai account's connectors stay out of a chat"
        );
        let coding = env(
            vars.into_iter(),
            Path::new("acct"),
            true,
            &Default::default(),
        );
        assert!(
            !coding
                .iter()
                .any(|(k, _)| k == "ENABLE_CLAUDEAI_MCP_SERVERS"),
            "a coding conversation has the user's own setup"
        );
        assert!(
            !coding
                .iter()
                .any(|(k, _)| k.to_string_lossy().starts_with("ANTHROPIC_")),
            "and never a key"
        );
        assert!(
            coding
                .iter()
                .any(|(k, v)| k == "CLAUDE_CODE_AUTO_CONNECT_IDE" && v == "0")
        );
        assert!(
            coding
                .iter()
                .any(|(k, v)| k == "FORCE_PROMPT_CACHING_5M" && v == "1"),
            "entries of 5 minutes, as the view's mark"
        );
        assert!(
            coding
                .iter()
                .any(|(k, v)| k == "CLAUDE_CODE_MODEL_CAPABILITIES" && v == "-mid_conv_system"),
            "its context before our text"
        );
        assert!(
            coding
                .iter()
                .any(|(k, v)| k == "MCP_CONNECTION_NONBLOCKING" && v == "false"),
            "its MCP servers there before the first request"
        );
        let theirs = [("claude_code_model_capabilities", "opus*=effort ")]
            .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let got = env(
            theirs.into_iter(),
            Path::new("acct"),
            true,
            &Default::default(),
        );
        assert_eq!(
            got.iter()
                .filter(|(k, _)| k
                    .to_string_lossy()
                    .eq_ignore_ascii_case("CLAUDE_CODE_MODEL_CAPABILITIES"))
                .map(|(_, v)| v.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            ["opus*=effort;-mid_conv_system"],
            "the user's own overrides kept, ours after"
        );
    }

    /// Bash kept and Git Bash found: the PowerShell tool off, that Bash named; PowerShell picked:
    /// its tool on, whatever the user's environment said.
    #[test]
    fn the_shell_the_settings_say_reaches_claude_code() {
        let get = |vars: &[(OsString, OsString)], k: &str| {
            vars.iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.to_string_lossy().into_owned())
        };
        let theirs = vec![(
            OsString::from("CLAUDE_CODE_USE_POWERSHELL_TOOL"),
            OsString::from("1"),
        )];
        let bash = crate::cli::Shell {
            bash: Some(r"C:\Git\bin\bash.exe".into()),
            ..Default::default()
        };
        let got = env(theirs.clone().into_iter(), Path::new("acct"), true, &bash);
        assert_eq!(
            get(&got, "CLAUDE_CODE_USE_POWERSHELL_TOOL").as_deref(),
            Some("0")
        );
        assert_eq!(
            get(&got, "CLAUDE_CODE_GIT_BASH_PATH").as_deref(),
            Some(r"C:\Git\bin\bash.exe")
        );
        let ps = crate::cli::Shell {
            powershell: true,
            ..Default::default()
        };
        let got = env(theirs.into_iter(), Path::new("acct"), true, &ps);
        assert_eq!(
            get(&got, "CLAUDE_CODE_USE_POWERSHELL_TOOL").as_deref(),
            Some("1")
        );
        // Neither: the user's own choice is not kept either (`CLAUDE_CODE_USE_` is taken out).
        let none = env(
            std::iter::empty(),
            Path::new("acct"),
            true,
            &Default::default(),
        );
        assert_eq!(get(&none, "CLAUDE_CODE_USE_POWERSHELL_TOOL"), None);
    }
}
