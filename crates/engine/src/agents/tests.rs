use super::*;
use alpaa_connectors::{AgentModel, AgentProfile};

/// A command line typed by the user, split as a shell would, and back.
#[test]
fn a_command_line_as_typed() {
    assert_eq!(words("gemini --acp"), ["gemini", "--acp"]);
    assert_eq!(
        words(r#"  "C:\Program Files\agent\agent.exe" acp --name 'my agent' "" "#),
        [
            r"C:\Program Files\agent\agent.exe",
            "acp",
            "--name",
            "my agent",
            ""
        ]
    );
    assert!(words("   ").is_empty());
    let args = vec!["acp".to_string(), "my agent".to_string()];
    assert_eq!(
        line(r"C:\x y\a.exe", &args),
        r#""C:\x y\a.exe" acp "my agent""#
    );
    assert_eq!(
        words(&line(r"C:\x y\a.exe", &args)),
        [r"C:\x y\a.exe", "acp", "my agent"]
    );
    // Arguments with quotes of their own come back as they were (a TOML value for `-c`).
    let quoted: Vec<String> = ["-c", r#"model="o3""#, "O'Neil"].map(String::from).to_vec();
    assert_eq!(words(&args_line(&quoted)), quoted);
}

/// From a preset, a second one of it, a command line of the user's own, and nothing.
#[test]
fn a_new_agent() {
    let gemini = preset("gemini").unwrap();
    let a = new_agent(Some(gemini), |_| false, None).unwrap();
    assert_eq!((a.id.as_str(), a.name.as_str()), ("gemini", "Gemini CLI"));
    assert_eq!(a.kind, ConnectorKind::Agent);
    let s = a.agent.as_ref().unwrap();
    assert_eq!(
        (s.command.as_str(), s.args.as_slice()),
        ("gemini", &["--acp".to_string()][..])
    );
    assert_eq!(s.preset.as_deref(), Some("gemini"));
    let b = new_agent(Some(gemini), |id| id == "gemini", None).unwrap();
    assert_eq!(
        (b.id.as_str(), b.name.as_str()),
        ("gemini-2", "Gemini CLI 2")
    );
    // The program's path as the system writes it: a backslash is no separator outside Windows.
    #[cfg(windows)]
    let line = r"C:\tools\my-agent.exe --stdio";
    #[cfg(not(windows))]
    let line = "/opt/tools/my-agent --stdio";
    let own = new_agent(None, |_| false, Some(line)).unwrap();
    assert_eq!((own.id.as_str(), own.name.as_str()), ("agent", "my-agent"));
    assert_eq!(own.agent.as_ref().unwrap().args, ["--stdio"]);
    assert_eq!(new_agent(None, |_| false, Some("  ")), None);
    assert_eq!(new_agent(None, |_| false, None), None);
}

/// What the agent told, into its settings; the connector's own copy of them.
#[test]
fn what_an_agent_told() {
    let mut settings = AgentSettings {
        command: "a".into(),
        ..AgentSettings::default()
    };
    merge(
        &mut settings,
        AgentFacts {
            models: vec![
                AgentModel {
                    id: "m1".into(),
                    name: "m1".into(),
                    efforts: Vec::new(),
                },
                AgentModel {
                    id: "m2".into(),
                    name: "Model Two".into(),
                    efforts: vec!["low".into(), "high".into()],
                },
            ],
            current: Some("m1".into()),
            images: true,
            sessions: true,
            plan: None,
            profiles: vec![
                AgentProfile {
                    id: "default".into(),
                    name: "default".into(),
                    about: None,
                },
                AgentProfile {
                    id: "spec".into(),
                    name: "Spec".into(),
                    about: Some("Plans first.".into()),
                },
            ],
            profile: Some("default".into()),
        },
    );
    assert_eq!(settings.images, Some(true));
    assert_eq!(settings.profile.as_deref(), Some("default"));
    assert_eq!(settings.profiles[0].name, None);
    assert_eq!(settings.profiles[1].label(), "Spec");
    assert_eq!(settings.profiles[1].about.as_deref(), Some("Plans first."));
    assert_eq!(
        settings.models[0].name, None,
        "a name that is the id is not written"
    );
    assert_eq!(settings.models[1].name.as_deref(), Some("Model Two"));
    assert_eq!(
        settings.models[1].efforts,
        ["low", "high"],
        "its efforts, as it offered them"
    );
    let mut c = new_agent(preset("kiro"), |_| false, None).unwrap();
    c.agent = Some(AgentSettings {
        env: [("K".to_string(), "v".to_string())].into(),
        ..settings
    });
    let cfg = config(&c);
    assert_eq!((cfg.name.as_str(), cfg.command.as_str()), ("Kiro", "a"));
    assert!(cfg.images);
    assert_eq!(cfg.env, [("K".to_string(), "v".to_string())]);
}

/// A preset's agent whose command the user changed signs in with the program it now runs,
/// alone, and with its own environment.
#[test]
fn an_agent_signs_in_with_the_program_it_runs() {
    let exe = std::env::current_exe().expect("the test binary");
    let mut c = new_agent(preset("gemini"), |_| false, None).expect("an agent");
    let a = c.agent.as_mut().expect("its settings");
    a.command = exe.to_string_lossy().into_owned();
    a.env.insert("K".into(), "v".into());
    let cmd = login_command(&c).expect("a sign-in");
    assert_eq!(std::path::Path::new(cmd.get_program()), exe);
    assert_eq!(cmd.get_args().count(), 0);
    let env: Vec<_> = cmd.get_envs().collect();
    assert_eq!(
        env,
        [(std::ffi::OsStr::new("K"), Some(std::ffi::OsStr::new("v")))]
    );
}
