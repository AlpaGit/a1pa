//! How Codex is started: its arguments, its environment, what its status command says.
//!
//! Codex's app server (`codex app-server`, verified with `codex app-server --help` and the app
//! server's protocol schema), for every call: our system prompt in place of Codex's
//! (`model_instructions_file`), without its permission, app, collaboration or environment
//! sections (no folder, no mode, no date before the view: a stable prefix), the account's
//! subscription whatever its config says (`model_provider`), and no memory of its own across
//! sessions (a second continuity beside the view).
//!
//! A coding conversation: the account's own setup (its `config.toml`, rules, AGENTS.md, MCP
//! servers, hooks, skills), Codex's own tools with its plan, and each mode's policies
//! (`policy`). A chat and a compaction: Codex's own tools, web search and project instructions
//! off, never asking (`chat_policy`), our MCP server only for a chat; a chat and a coding turn keep
//! the code mode (`CODE_MODE`), and our tools are tools of their own beside it, never deferred;
//! the app server reads the account's `config.toml` all the same (it has no option to leave it
//! out). What its code mode still nests in `exec` of its own (`apply_patch`, which its model
//! catalog gives a model whatever the settings) is left out of `exec` in a chat.

use std::ffi::OsString;
use std::path::Path;

use alpaa_core::{Mode, Work};
use serde_json::{Value, json};

use super::{AccountStatus, SERVER, toml_str};
use crate::classify;

/// What is taken out of Codex's environment, by name prefix (any case). Only what would bill
/// another way than the account's subscription, sign in another way than its `CODEX_HOME`
/// says, or tie this CLI to a Codex session the app was started from; the rest stays,
/// `CODEX_CA_CERTIFICATE` and the proxies first (a company network needs them).
pub(crate) const STRIP: [&str; 7] = [
    // The OpenAI API's settings: keys, base URLs, organization and project.
    "OPENAI_",
    // Azure OpenAI's keys and endpoints.
    "AZURE_OPENAI_",
    // A key `codex exec` bills to in place of the account's login.
    "CODEX_API_KEY",
    // Where Codex refreshes its session: the account's own service only.
    "CODEX_REFRESH_TOKEN_URL_OVERRIDE",
    // The account is the config dir's, set apart.
    "CODEX_HOME",
    // A Codex session the app was started from (a shell inside it): its sandbox markers and
    // its thread.
    "CODEX_SANDBOX",
    "CODEX_THREAD_ID",
];

/// Codex features that bring tools of its own, off in a chat and a compaction: none may run
/// beside ours. Its code mode is one (`CODE_MODE`), on wherever a tool must be reached through it.
/// Turned off by `--disable`, which Codex refuses for a name it does not know: only names every
/// version a1pa runs knows (the others go by `LATER_TOOLS`).
const OWN_TOOLS: [&str; 17] = [
    "shell_tool",
    "unified_exec",
    "apps",
    "plugins",
    "multi_agent",
    "image_generation",
    "browser_use",
    "computer_use",
    "in_app_browser",
    "goals",
    "hooks",
    "skill_search",
    "sleep_tool",
    "tool_suggest",
    "view_image",
    CODE_MODE,
    "memories",
];

/// More of Codex's own tools, off in a chat and a compaction by its config (`features.<name>`),
/// which a version that does not know a name leaves as it is: tools still being built (asking
/// for permissions, waiting for an environment, a message to the user, a new context window, a
/// search of its own, its second way of starting agents), off by default in 0.166 and turned on
/// by the account's `config.toml` or a later version, and a browser outside its app, on by
/// default.
const LATER_TOOLS: [&str; 7] = [
    "request_permissions_tool",
    "deferred_executor",
    "send_message_to_user_async",
    "token_budget",
    "standalone_web_search",
    "multi_agent_v2",
    "browser_use_external",
];

/// Codex features off in every call, a coding turn's included, by its config as `LATER_TOOLS`:
/// tools of a third party made searchable again in its code mode (`zoom` among them, deferred
/// behind a search), MCP tools named without their server (`mcp__a1pa` would no longer name
/// ours), and the time told to the model at each turn (a date in the request, which no cache
/// keeps). Each off by default in 0.166, turned on by the account's `config.toml` or a later
/// version.
const NEVER_ON: [&str; 3] = [
    "code_mode_only_strict_3p_tools",
    "non_prefixed_mcp_tool_names",
    "current_time_reminder",
];

/// Codex's code mode. Codex 0.166 lists all its models but one as `code_mode_only` (its model
/// list), and such a model sees only the code mode's `exec` and `wait`, each tool a function
/// inside `exec` (`tools.mcp__a1pa__zoom(…)`), whether the code-mode host runs or not. Without
/// the host, `exec` fails ("Code mode will fail closed", its source): the model of a chat reached
/// neither `zoom` nor any other tool of ours (seen at a real trial on 2026-11-12). For such a
/// model the host on or off leaves the request as it is (the same tools, the same words): a chat
/// and a coding turn keep it on, a compaction (no tool to reach) off, their prefixes and caches
/// unchanged. A model listed without a tool mode (`gpt-5.5`) calls its tools directly, unless the
/// account's `config.toml` turns on `code_mode` itself: then through `exec`, which the host serves
/// (without it, such a model falls back to calling them directly).
const CODE_MODE: &str = "code_mode_host";

/// The environment of an account's Codex, from `vars` (the app's own).
pub(crate) fn env(
    vars: impl Iterator<Item = (OsString, OsString)>,
    home: &Path,
) -> Vec<(OsString, OsString)> {
    // A server of a1pa's conversations it starts is marked so, as Claude Code's (`INSIDE`), where
    // Codex hands its environment on.
    let set = [
        ("CODEX_HOME", home.as_os_str()),
        (super::INSIDE, std::ffi::OsStr::new("1")),
    ];
    super::env_from(vars, &STRIP, &set)
}

/// What `codex login status` says.
pub(crate) fn status(out: &str) -> AccountStatus {
    if out.contains("Logged in using ChatGPT") {
        AccountStatus::SignedIn { plan: None }
    } else if out.contains("Logged in using an API key") || out.contains("Logged in using API key")
    {
        AccountStatus::ApiKey
    } else if out.contains("Not logged in") {
        AccountStatus::SignedOut
    } else {
        AccountStatus::Unknown(classify::clip(out.trim(), 300))
    }
}

/// Our MCP server's settings, required (a call never runs without the memory) and never asked
/// about (its tools only read it); a call of its tools may take as long as an image does (several
/// minutes, past Codex's own 300 s for a tool, its source).
fn our_server(url: &str) -> [String; 4] {
    [
        format!("mcp_servers.{SERVER}.url={}", toml_str(url)),
        format!("mcp_servers.{SERVER}.default_tools_approval_mode=\"approve\""),
        format!("mcp_servers.{SERVER}.required=true"),
        format!("mcp_servers.{SERVER}.tool_timeout_sec=900"),
    ]
}

/// The MCP servers the account's `config.toml` sets up (`[mcp_servers.<name>]`), ours aside:
/// the names a `-c` override can reach (letters, digits, `_` and `-`, as Codex names them).
/// None if the file is not TOML (Codex would refuse it anyway).
pub(crate) fn their_servers(config: &str) -> Vec<String> {
    let Ok(table) = toml::from_str::<toml::Table>(config) else {
        return Vec::new();
    };
    let Some(servers) = table.get("mcp_servers").and_then(|v| v.as_table()) else {
        return Vec::new();
    };
    servers
        .keys()
        .filter(|name| {
            name.as_str() != SERVER
                && !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
        .cloned()
        .collect()
}

/// The arguments of Codex's app server for one call. The model, its effort and the mode's
/// policies go with the thread and its turns. `chat`: a chat or a compaction, with Codex's own
/// tools, web search, project instructions, its notify program and the account's MCP servers
/// (`chat` names them) off, never asking: what the app server lets us turn off of the account's
/// setup, as it reads its `config.toml` all the same. An override is merged into that file, so
/// a server goes off by its own `enabled`. A chat (our server, `mcp`) and a coding turn keep
/// the code mode on (`CODE_MODE`), turned on in so many words: the account's `config.toml` may
/// turn it off, and no tool, `zoom` included, is reached without it.
///
/// `prompt` None: Smart-Compact off (docs/MEMORY.md §9 bis), Codex's own prompt with its
/// sections (folder, date, permissions) on the conversation's own thread, as a session of its
/// own has them (the user's instructions go with the thread, `developerInstructions`).
///
/// `outside`: the account's `config.toml` sets up the server of a1pa's conversations (`OUTSIDE`),
/// tied by the user for Codex started outside a1pa: off in every call of a1pa's own.
pub(crate) fn app_args(
    prompt: Option<&Path>,
    mcp: Option<&str>,
    chat: Option<&[String]>,
    outside: bool,
) -> Vec<String> {
    // A compaction has no tool to reach; a chat reaches ours, a coding turn every tool.
    let on: &[&str] = if chat.is_some() && mcp.is_none() {
        &[]
    } else {
        &[CODE_MODE]
    };
    args_with(prompt, mcp, chat, outside, on)
}

/// `app_args`, with `on` among Codex's own tools turned on in so many words (in a chat or a
/// compaction, the others off).
fn args_with(
    prompt: Option<&Path>,
    mcp: Option<&str>,
    chat: Option<&[String]>,
    outside: bool,
    on: &[&str],
) -> Vec<String> {
    // Allocated: the command line, once per call.
    let mut config = Vec::new();
    if let Some(prompt) = prompt {
        config.extend([
            format!(
                "model_instructions_file={}",
                toml_str(&prompt.display().to_string())
            ),
            // The folder, the mode, the date and the account's apps are the turn's state: they
            // go after the view, never before it.
            "include_permissions_instructions=false".to_string(),
            "include_apps_instructions=false".into(),
            "include_collaboration_mode_instructions=false".into(),
            "include_environment_context=false".into(),
        ]);
    }
    config.extend([
        "model_reasoning_summary=\"auto\"".to_string(),
        // The account's subscription, whatever provider its config names.
        "model_provider=\"openai\"".into(),
    ]);
    // Allocated: each override's words, once per call.
    config.extend(NEVER_ON.iter().map(|f| format!("features.{f}=false")));
    if let Some(theirs) = chat {
        config.extend([
            "approval_policy=\"never\"".to_string(),
            "project_doc_max_bytes=0".into(),
            "web_search=\"disabled\"".into(),
            "notify=[]".into(),
            // Its tools that its config turns on, its plan and its questions to the user (on by
            // default): the model sees only a1pa's fixed tools.
            "tools.update_plan.enabled=false".into(),
            "tools.experimental_request_user_input.enabled=false".into(),
        ]);
        // Allocated: as above.
        config.extend(LATER_TOOLS.iter().map(|f| format!("features.{f}=false")));
        // What its code mode still nests in `exec` of its own (`apply_patch`, which its model
        // catalog gives a model whatever the settings, its MCP resources' reading, its clock):
        // left out of `exec`, where nothing of ours is. A model its catalog lists with no tool
        // mode (`gpt-5.5` in 0.166) calls them directly, beside ours: its chat is read-only and
        // never asks (`chat_policy`), so nothing is written; code mode forced on it would make
        // it worse, as Codex's own warning says (docs/CONNECTORS.md §6.5).
        config.push("features.code_mode.excluded_tool_namespaces=[\"functions\",\"clock\"]".into());
        config.extend(
            theirs
                .iter()
                .map(|name| format!("mcp_servers.{name}.enabled=false")),
        );
    }
    if outside && chat.is_none() {
        config.push(format!("mcp_servers.{}.enabled=false", super::OUTSIDE));
    }
    if chat.is_none() {
        // Its plan (docs/CONNECTORS.md §6.17): Codex registers `update_plan` only when its
        // config turns it on (`tools.update_plan.enabled`, false by default in 0.166: its source,
        // `UpdatePlanToolConfig`, read 2026-11-12; its docs say nothing of it).
        config.push("tools.update_plan.enabled=true".into());
    }
    if let Some(url) = mcp {
        config.extend(our_server(url));
        // Our tools as tools of their own, beside `exec` and `wait`: never deferred behind a
        // search of Codex's (its 0.166 defers every MCP tool for a model that can search), nor
        // only inside its code mode. The model sees `zoom` the way any provider's model does.
        config.push(format!(
            "features.code_mode.direct_only_tool_namespaces=[\"mcp__{SERVER}\"]"
        ));
    }
    let mut out = vec!["app-server".to_string()];
    for c in config {
        out.extend(["-c".into(), c]);
    }
    let off: &[&str] = if chat.is_some() {
        &OWN_TOOLS
    } else {
        // A coding turn keeps Codex's own tools, but not its memories, its goals nor its images:
        // a goal of Codex's own would live under the thread id a1pa reuses and start turns by
        // itself, behind a1pa's back (goals are a1pa's, the same for every provider); an image
        // goes through a1pa's `generate_image`, whose image shows, and which asks this account's
        // Codex in its turn when it is the one to make it (docs/CONNECTORS.md §6.19).
        &["memories", "goals", "image_generation"]
    };
    for feature in off.iter().filter(|f| !on.contains(f)) {
        out.extend(["--disable".into(), (*feature).into()]);
    }
    for feature in on {
        out.extend(["--enable".into(), (*feature).into()]);
    }
    out
}

/// The arguments of Codex's app server for an image (`codex_image`): a chat's without our server
/// (`app_args`, our `prompt`, the account's MCP servers `theirs` off, never asking), with its own
/// image tool the only one of its tools on, and its code mode, the only way a model of Codex's
/// catalog calls it (`CODE_MODE`). Both turned on in so many words (`--enable`): the account's
/// `config.toml` may turn them off.
pub(crate) fn image_args(prompt: &Path, theirs: &[String]) -> Vec<String> {
    args_with(
        Some(prompt),
        None,
        Some(theirs),
        false,
        &["image_generation", CODE_MODE],
    )
}

/// A chat's or a compaction's policies: never asking, nothing written (it has no tools of
/// Codex's own anyway).
pub(crate) fn chat_policy() -> Policy {
    Policy {
        approval: "never",
        reviewer: "user",
        sandbox: "read-only",
        sandbox_policy: json!({"type": "readOnly"}),
    }
}

/// A mode's policies on Codex: when it asks, who answers, its sandbox. Supervised works in
/// `workspace-write`, not `read-only` (decided 2026-11-08): Codex still asks before every command
/// it does not know as safe (`untrusted`), and a command once approved must really write in the
/// folders (seen live on Windows: an approved one kept the read-only sandbox, and what it wrote
/// failed).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Policy {
    /// When Codex asks: `untrusted` (all but its known-safe commands), `on-request` (what would
    /// leave the sandbox), `never`.
    pub approval: &'static str,
    /// Who answers: the user, or Codex's own review (`auto_review`), which asks the user only
    /// about what it will not approve.
    pub reviewer: &'static str,
    /// The thread's sandbox.
    pub sandbox: &'static str,
    /// The turn's sandbox: the other folders are writable beside the first.
    pub sandbox_policy: Value,
}

pub(crate) fn policy(work: &Work) -> Policy {
    // Codex takes only absolute roots.
    let roots: Vec<String> = work
        .extra()
        .iter()
        .map(|d| {
            std::path::absolute(d)
                .unwrap_or_else(|_| d.clone())
                .display()
                .to_string()
        })
        .collect();
    let workspace = json!({"type": "workspaceWrite", "writableRoots": roots});
    let (approval, reviewer, sandbox, sandbox_policy) = match work.mode {
        // Reads only: nothing asked, nothing written (what would write fails in the sandbox).
        Mode::Plan => ("never", "user", "read-only", json!({"type": "readOnly"})),
        Mode::Supervised => ("untrusted", "user", "workspace-write", workspace.clone()),
        Mode::Edits => ("on-request", "user", "workspace-write", workspace),
        Mode::Auto => ("on-request", "auto_review", "workspace-write", workspace),
        Mode::Full => (
            "never",
            "user",
            "danger-full-access",
            json!({"type": "dangerFullAccess"}),
        ),
    };
    Policy {
        approval,
        reviewer,
        sandbox,
        sandbox_policy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses() {
        assert_eq!(
            status("WARNING: proceeding\nLogged in using ChatGPT\n"),
            AccountStatus::SignedIn { plan: None }
        );
        assert_eq!(status("Not logged in"), AccountStatus::SignedOut);
        assert_eq!(
            status("Logged in using an API key - sk-proj-***ABCD"),
            AccountStatus::ApiKey
        );
        assert!(matches!(status("boom"), AccountStatus::Unknown(_)));
    }

    #[test]
    fn the_app_server_of_a_chat() {
        let theirs = their_servers(
            "model = \"x\"\n[mcp_servers.docs]\ncommand = \"d\"\n[mcp_servers.a1pa]\nurl = \"u\"\n\
             [mcp_servers.\"odd.name\"]\ncommand = \"o\"\n",
        );
        assert_eq!(
            theirs,
            ["docs"],
            "ours aside, and what an override can't name"
        );
        assert!(their_servers("not = [toml").is_empty());
        assert!(their_servers("").is_empty());
        let a = app_args(
            Some(Path::new("p.md")),
            Some("http://127.0.0.1:9/mcp"),
            Some(&theirs),
            false,
        );
        let configs: Vec<&str> = a
            .windows(2)
            .filter(|w| w[0] == "-c")
            .map(|w| w[1].as_str())
            .collect();
        assert!(configs.contains(&r#"model_instructions_file="p.md""#));
        assert!(configs.contains(&r#"approval_policy="never""#));
        assert!(configs.contains(&"project_doc_max_bytes=0"));
        assert!(configs.contains(&r#"web_search="disabled""#));
        assert!(configs.contains(&"notify=[]"));
        assert!(configs.contains(&"mcp_servers.docs.enabled=false"));
        assert!(configs.contains(&r#"mcp_servers.a1pa.url="http://127.0.0.1:9/mcp""#));
        for c in [
            "tools.update_plan.enabled=false",
            "tools.experimental_request_user_input.enabled=false",
            "features.request_permissions_tool=false",
            "features.current_time_reminder=false",
            r#"features.code_mode.direct_only_tool_namespaces=["mcp__a1pa"]"#,
            r#"features.code_mode.excluded_tool_namespaces=["functions","clock"]"#,
        ] {
            assert!(configs.contains(&c), "{c}: only our tools, ours direct");
        }
        let off: Vec<&str> = a
            .windows(2)
            .filter(|w| w[0] == "--disable")
            .map(|w| w[1].as_str())
            .collect();
        assert!(
            off.contains(&"shell_tool") && off.contains(&"memories"),
            "{off:?}"
        );
        assert!(
            a.windows(2).any(|w| w == ["--enable", CODE_MODE]) && !off.contains(&CODE_MODE),
            "the code mode, the way to our tools"
        );
        let none = app_args(Some(Path::new("p.md")), None, Some(&[]), false);
        assert!(
            !none.iter().any(|x| x.contains("mcp_servers")),
            "a compaction: no tools"
        );
        assert!(
            none.windows(2).any(|w| w == ["--disable", CODE_MODE]),
            "nor the code mode that would reach them"
        );
        assert_eq!(chat_policy().approval, "never");
        assert_eq!(chat_policy().sandbox, "read-only");
    }

    #[test]
    fn keys_never_reach_the_cli() {
        let vars = [
            ("OPENAI_API_KEY", "sk-x"),
            ("codex_api_key", "sk-y"),
            ("AZURE_OPENAI_API_KEY", "z"),
            ("CODEX_HOME", "elsewhere"),
            ("CODEX_SANDBOX_NETWORK_DISABLED", "1"),
            ("CODEX_CA_CERTIFICATE", "corp.pem"),
            ("PATH", "bin"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let got = env(vars.into_iter(), Path::new("acct"));
        assert_eq!(
            got,
            [
                ("CODEX_CA_CERTIFICATE", "corp.pem"),
                ("PATH", "bin"),
                ("CODEX_HOME", "acct"),
                ("A1PA_INSIDE", "1")
            ]
            .map(|(k, v)| (OsString::from(k), OsString::from(v)))
            .to_vec()
        );
    }

    #[test]
    fn the_app_server_of_a_coding_call() {
        let a = app_args(
            Some(Path::new("p.md")),
            Some("http://127.0.0.1:9/mcp"),
            None,
            true,
        );
        assert_eq!(a[0], "app-server");
        let configs: Vec<&str> = a
            .windows(2)
            .filter(|w| w[0] == "-c")
            .map(|w| w[1].as_str())
            .collect();
        assert!(configs.contains(&r#"model_instructions_file="p.md""#));
        assert!(configs.contains(&"include_environment_context=false"));
        assert!(configs.contains(&"include_permissions_instructions=false"));
        assert!(configs.contains(&r#"model_provider="openai""#));
        assert!(configs.contains(&r#"mcp_servers.a1pa.url="http://127.0.0.1:9/mcp""#));
        assert!(configs.contains(&"mcp_servers.a1pa.required=true"));
        assert!(
            configs.contains(&"tools.update_plan.enabled=true"),
            "its plan, which it leaves out unless told"
        );
        assert!(
            configs.contains(&r#"features.code_mode.direct_only_tool_namespaces=["mcp__a1pa"]"#)
                && configs.contains(&"features.code_mode_only_strict_3p_tools=false")
                && configs.contains(&"features.non_prefixed_mcp_tool_names=false"),
            "our tools direct, never deferred, under their server's name"
        );
        assert!(
            configs.contains(&"mcp_servers.a1pa-conversations.enabled=false"),
            "the server of a1pa's conversations, tied by the user: never in a1pa's own calls"
        );
        assert!(
            !configs
                .iter()
                .any(|c| c.starts_with("project_doc_max_bytes")),
            "the folder's AGENTS.md is read"
        );
        assert!(!a.iter().any(|x| x == "--ignore-user-config"));
        let off: Vec<&str> = a
            .windows(2)
            .filter(|w| w[0] == "--disable")
            .map(|w| w[1].as_str())
            .collect();
        assert_eq!(
            off,
            ["memories", "goals", "image_generation"],
            "its own tools, but no memory, goal nor image of its own"
        );
        assert!(
            a.windows(2).any(|w| w == ["--enable", CODE_MODE]),
            "the code mode, the way to every tool"
        );
    }

    #[test]
    fn each_mode_has_its_policies_and_supervised_writes_once_approved() {
        let work = |mode| Work::new(vec!["D:/p".into(), "D:/lib".into()], mode).unwrap();
        let got: Vec<(&str, &str, &str, Value)> = Mode::ALL
            .iter()
            .map(|m| {
                let p = policy(&work(*m));
                (p.approval, p.reviewer, p.sandbox, p.sandbox_policy)
            })
            .collect();
        let lib = std::path::absolute("D:/lib").unwrap().display().to_string();
        let workspace = json!({"type": "workspaceWrite", "writableRoots": [lib]});
        assert_eq!(
            got,
            [
                ("never", "user", "read-only", json!({"type": "readOnly"})),
                ("untrusted", "user", "workspace-write", workspace.clone()),
                ("on-request", "user", "workspace-write", workspace.clone()),
                ("on-request", "auto_review", "workspace-write", workspace),
                (
                    "never",
                    "user",
                    "danger-full-access",
                    json!({"type": "dangerFullAccess"})
                ),
            ]
        );
    }
}
