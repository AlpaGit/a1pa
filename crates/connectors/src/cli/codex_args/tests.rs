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
        "a background call: no tools"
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
