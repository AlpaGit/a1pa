//! The user's MCP servers in the terminal: each with where it was set up and its state, how the
//! one highlighted is reached; Enter turns it off or on again at once, sent to the host; an
//! answer to an earlier read never undoes it.

use alpaa_engine::lang::Lang;
use alpaa_engine::user_mcp::{McpList, Origin, ServerView, State};
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, type_text};
use crate::port::Msg;

fn servers(sentry: State) -> McpList {
    let servers = vec![
        ServerView {
            name: "docs".into(),
            origin: Origin::Project("app".into()),
            how: "npx -y docs-mcp".into(),
            state: State::Running(3),
        },
        ServerView {
            name: "sentry".into(),
            origin: Origin::Codex,
            how: "https://mcp.sentry.dev/mcp".into(),
            state: sentry,
        },
    ];
    McpList {
        of: Some("a".into()),
        servers,
        unread: vec![".claude.json".into()],
    }
}

#[test]
fn the_mcp_dialog_turns_a_server_off_at_once() {
    for (l, running, waiting, off) in [
        (
            Lang::En,
            "app/.mcp.json, running, 3 tools",
            "Codex, starts at its first use",
            "Codex, off",
        ),
        (
            Lang::Fr,
            "app/.mcp.json, en marche, 3 outils",
            "Codex, démarre au premier usage",
            "Codex, coupé",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('k'));
            type_text(&mut a, "mcp");
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Mcp(_))));
            assert!(a.port.took("read mcp Some(\"a\") 1"), "for the one shown");
            a.handle(Msg::Mcp(1, servers(State::Waiting)));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} mcp"), &lines);
                assert!(has(&lines, running) && has(&lines, waiting), "{lines:?}");
                assert!(has(&lines, "npx -y docs-mcp"), "{lines:?}");
                assert!(
                    has(&lines, ".claude.json"),
                    "a file that does not read: {lines:?}"
                );
            }
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("mcp Some(\"a\") sentry off true"));
            assert!(a.port.took("read mcp Some(\"a\") 2"));
            let (lines, _) = draw(&mut a, 80, 24);
            assert!(has(&lines, off), "shown at once: {lines:?}");
            // The answer to the first read comes late: it is not the last asked for.
            a.handle(Msg::Mcp(1, servers(State::Waiting)));
            let (lines, _) = draw(&mut a, 80, 24);
            assert!(has(&lines, off), "{lines:?}");
        });
    }
}
