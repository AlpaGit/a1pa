//! The user's MCP servers in words, in French and in English (AGENTS.md §9), the same in the
//! window's settings and the terminal's dialog.

use std::borrow::Cow;

use super::{Origin, ServerView, State};

crate::texts! {
    mcp_title { fr: "Serveurs MCP", en: "MCP servers" }
    mcp_body {
        fr: "Les serveurs MCP réglés pour Claude Code, Codex, un dossier ou a1pa. Les conversations par clé API ou par un serveur de modèles s'en servent, les agents de code gardent les leurs. Couper un serveur le coupe par son nom, partout où il est réglé.",
        en: "The MCP servers set up for Claude Code, Codex, a folder or a1pa. Conversations through an API key or a model server use them, coding agents keep their own. Turning a server off turns it off by its name, wherever it is set up.",
    }
    /// The conversation whose folders the list read (a folder's `.mcp.json`).
    mcp_of { fr: "Avec les serveurs des dossiers de « {title} ».", en: "With the servers of the folders of \"{title}\"." }
    mcp_of_untitled { fr: "Avec les serveurs des dossiers de la conversation montrée.", en: "With the servers of the folders of the conversation shown." }
    mcp_none {
        fr: "Aucun serveur MCP trouvé : ajoutes-en un dans le .mcp.json d'un dossier, dans les réglages de Claude Code ou de Codex, ou dans ceux d'a1pa ([mcp.nom], à écrire quand a1pa est fermé : il les lit au démarrage). Les serveurs d'un dossier se montrent avec une conversation de ce dossier.",
        en: "No MCP server found: add one in a folder's .mcp.json, in Claude Code's or Codex's settings, or in a1pa's ([mcp.name], to write while a1pa is closed: it reads them as it starts). A folder's servers show with a conversation of that folder.",
    }
    mcp_reading { fr: "Lecture des réglages…", en: "Reading the settings…" }
    /// A file where servers may be that does not read.
    mcp_unread_file { fr: "{file} ne se lit pas : ses serveurs n'apparaissent pas ici.", en: "{file} does not read: its servers do not show here." }
    /// Where a server was set up.
    mcp_from_a1pa { fr: "réglages d'a1pa", en: "a1pa's settings" }
    mcp_from_project { fr: "{folder}/.mcp.json", en: "{folder}/.mcp.json" }
    mcp_from_claude { fr: "Claude Code", en: "Claude Code" }
    mcp_from_codex { fr: "Codex", en: "Codex" }
    /// Its state, read without starting it.
    mcp_off { fr: "coupé", en: "off" }
    mcp_unread { fr: "joint d'une façon qu'a1pa ne parle pas", en: "reached in a way a1pa does not speak" }
    mcp_waiting { fr: "démarre au premier usage", en: "starts at its first use" }
    mcp_running_one { fr: "en marche, 1 outil", en: "running, 1 tool" }
    mcp_running { fr: "en marche, {n} outils", en: "running, {n} tools" }
    /// Its one action, turning it off or on again.
    mcp_turn_off { fr: "Couper", en: "Turn off" }
    mcp_turn_on { fr: "Activer", en: "Turn on" }
}

/// Where a server was set up, in words.
pub fn origin(view: &ServerView) -> Cow<'static, str> {
    match &view.origin {
        Origin::A1pa => Cow::Borrowed(mcp_from_a1pa()),
        // Allocated: the folder's name in its words, once per drawing.
        Origin::Project(folder) => Cow::Owned(mcp_from_project().replace("{folder}", folder)),
        Origin::ClaudeCode => Cow::Borrowed(mcp_from_claude()),
        Origin::Codex => Cow::Borrowed(mcp_from_codex()),
    }
}

/// Its state, in words.
pub fn state(view: &ServerView) -> Cow<'static, str> {
    match view.state {
        State::Off => Cow::Borrowed(mcp_off()),
        State::Unread => Cow::Borrowed(mcp_unread()),
        State::Waiting => Cow::Borrowed(mcp_waiting()),
        State::Running(1) => Cow::Borrowed(mcp_running_one()),
        // Allocated: the count in its words, once per drawing.
        State::Running(n) => Cow::Owned(mcp_running().replace("{n}", &n.to_string())),
    }
}

/// Where it was set up and its state, on one line: "Codex, off".
pub fn line(view: &ServerView) -> String {
    // Allocated: the line's words, once per drawing.
    format!("{}, {}", origin(view), state(view))
}

/// The conversation the list was read for, in one line (None: no folder of its own).
pub fn of(title: Option<&str>) -> Cow<'static, str> {
    match title.map(str::trim).filter(|t| !t.is_empty()) {
        // Allocated: the title in its words, once per drawing.
        Some(t) => Cow::Owned(mcp_of().replace("{title}", &crate::words::plain(t))),
        None => Cow::Borrowed(mcp_of_untitled()),
    }
}
