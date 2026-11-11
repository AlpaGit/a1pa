use std::cell::Cell;

use super::*;

/// What `print` writes for `vars`, with `before` and `after` around it as startup files print.
fn printed(vars: &[(&str, &str)], before: &str, after: &str) -> Vec<u8> {
    let map: BTreeMap<&str, &str> = vars.iter().copied().collect();
    let mut out = before.as_bytes().to_vec();
    out.extend_from_slice(START);
    out.extend_from_slice(&serde_json::to_vec(&map).unwrap());
    out.extend_from_slice(END);
    out.extend_from_slice(after.as_bytes());
    out
}

/// What a1pa prints when the shell starts it reads back as its own environment; what the startup
/// files print around the marks is left aside; without marks, or with something else between
/// them, nothing is read.
#[test]
fn the_environment_is_read_between_its_marks() {
    let mut own = Vec::new();
    write(&mut own).unwrap();
    let back = read(&own).unwrap();
    // Each variable as the process has it (named as this platform names it: `Path` on Windows).
    let all: BTreeMap<String, String> = std::env::vars().collect();
    assert!(back == all, "a round trip of `print`");
    assert!(whole(&own));

    let out = printed(
        &[
            ("PATH", "/home/me/.nvm/bin:/usr/bin"),
            ("NOTE", "a \"quoted\"\nline, été"),
        ],
        "Welcome back\n__A1PA_LOGIN_ENV_START__ said by a greeting\n",
        "bye\n",
    );
    let vars = read(&out).unwrap();
    assert_eq!(vars["PATH"], "/home/me/.nvm/bin:/usr/bin");
    assert_eq!(vars["NOTE"], "a \"quoted\"\nline, été");
    assert_eq!(read(b"PATH=/usr/bin\n"), None);
    let mut cut = printed(&[("A", "1")], "", "");
    cut.truncate(cut.len() - 3);
    assert_eq!(read(&cut), None, "an end mark cut off");
    assert!(!whole(&cut), "still waited on");
    let mut wrong = START.to_vec();
    wrong.extend_from_slice(b"not json");
    wrong.extend_from_slice(END);
    assert_eq!(read(&wrong), None);
}

/// The interactive try first; when it prints nothing, fails or runs late, a plain login shell
/// with the time left of the 30 s; none at all past them; both reasons said.
#[test]
fn a_failed_interactive_shell_falls_back_within_the_limit() {
    let base = Instant::now();
    let spent = Cell::new(Duration::ZERO);
    let clock = || base + spent.get();
    let tries = Cell::new(Vec::<(bool, Duration)>::new());
    let log = |interactive: bool, limit: Duration| {
        let mut t = tries.take();
        t.push((interactive, limit));
        tries.set(t);
    };

    // Read at once: no second try.
    let got = capture(&clock, &mut |i, l| {
        log(i, l);
        Ok((printed(&[("PATH", "/a")], "", ""), Some(0)))
    });
    assert_eq!(got.unwrap()["PATH"], "/a");
    assert_eq!(tries.take(), vec![(true, FIRST)]);

    // Nothing printed in 2 s (an error in a startup file): the plain shell gets the 28 s left.
    let got = capture(&clock, &mut |i, l| {
        log(i, l);
        if i {
            spent.set(spent.get() + Duration::from_secs(2));
            Ok((b"zsh: bad option\n".to_vec(), Some(1)))
        } else {
            Ok((printed(&[("PATH", "/b")], "", ""), Some(0)))
        }
    });
    assert_eq!(got.unwrap()["PATH"], "/b");
    assert_eq!(
        tries.take(),
        vec![(true, FIRST), (false, Duration::from_secs(28))]
    );

    // Stopped at its 20 s: the plain shell gets the last 10 s, and both reasons are said.
    spent.set(Duration::ZERO);
    let got = capture(&clock, &mut |i, l| {
        log(i, l);
        spent.set(spent.get() + l);
        match i {
            true => Err(Failed::Late),
            false => Ok((Vec::new(), Some(127))),
        }
    });
    assert_eq!(got, Err((Failed::Late, Some(Failed::Unread(Some(127))))));
    assert_eq!(
        tries.take(),
        vec![(true, FIRST), (false, Duration::from_secs(10))]
    );

    // The whole time gone in the first try: no second one.
    spent.set(Duration::ZERO);
    let got = capture(&clock, &mut |i, l| {
        log(i, l);
        spent.set(spent.get() + LIMIT);
        Err(Failed::Start("no such file".into()))
    });
    assert_eq!(got, Err((Failed::Start("no such file".into()), None)));
    assert_eq!(tries.take(), vec![(true, FIRST)]);
}

/// Only what differs is laid over, never what describes the shell that printed it, nor the
/// desktop session a1pa has already, nor what no program could take; the login PATH first, then
/// the launcher's own folders it lacks.
#[test]
fn only_the_users_setup_is_taken() {
    let vars: BTreeMap<String, String> = [
        ("PATH", "/home/me/.nvm/bin:/usr/bin"),
        ("HOME", "/home/me"),
        ("SHLVL", "2"),
        ("_", "/opt/a1pa/a1pa"),
        ("GPG_TTY", "not a tty"),
        ("DISPLAY", ":1"),
        ("WAYLAND_DISPLAY", "wayland-0"),
        ("BAD", "a\0b"),
        ("NVM_DIR", "/home/me/.nvm"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let path = std::env::join_paths(["/usr/bin", "/opt/app/usr/bin"]).unwrap();
    let now = |k: &str| match k {
        "PATH" => Some(path.clone()),
        "HOME" => Some("/home/me".into()),
        "DISPLAY" => Some(":0".into()),
        _ => None,
    };
    let merged = std::env::join_paths(["/home/me/.nvm/bin", "/usr/bin", "/opt/app/usr/bin"]);
    let login = std::env::join_paths(["/home/me/.nvm/bin", "/usr/bin"]).unwrap();
    // The login PATH as the test writes it, in this platform's separator.
    let vars: BTreeMap<String, String> = vars
        .into_iter()
        .map(|(k, v)| match k.as_str() {
            "PATH" => (k, login.to_string_lossy().into_owned()),
            _ => (k, v),
        })
        .collect();
    assert_eq!(
        changes(vars, now),
        vec![
            ("NVM_DIR".into(), "/home/me/.nvm".into()),
            ("PATH".into(), merged.unwrap()),
            ("WAYLAND_DISPLAY".into(), "wayland-0".into()),
        ]
    );
}
