//! What a turn's tool calls did, in French and in English (AGENTS.md §9), the same in every
//! interface: the folded line ("4 fichiers lus, 2 fichiers modifiés, 1 commande") and, unfolded,
//! one line per call.

use super::{Act, Activity};

crate::texts! {
    files_read_one { fr: "1 fichier lu", en: "1 file read" }
    files_read_many { fr: "{n} fichiers lus", en: "{n} files read" }
    files_changed_one { fr: "1 fichier modifié", en: "1 file changed" }
    files_changed_many { fr: "{n} fichiers modifiés", en: "{n} files changed" }
    /// Changes refused or failed: no file changed by them.
    refused_one { fr: "1 modification non faite", en: "1 change not made" }
    refused_many { fr: "{n} modifications non faites", en: "{n} changes not made" }
    /// Commands the user declined: they never ran.
    not_run_one { fr: "1 commande non lancée", en: "1 command not run" }
    not_run_many { fr: "{n} commandes non lancées", en: "{n} commands not run" }
    commands_one { fr: "1 commande", en: "1 command" }
    commands_many { fr: "{n} commandes", en: "{n} commands" }
    searches_one { fr: "1 recherche", en: "1 search" }
    searches_many { fr: "{n} recherches", en: "{n} searches" }
    web_one { fr: "1 recherche web", en: "1 web search" }
    web_many { fr: "{n} recherches web", en: "{n} web searches" }
    images_one { fr: "1 image", en: "1 image" }
    images_many { fr: "{n} images", en: "{n} images" }
    unmade_one { fr: "1 image non faite", en: "1 image not made" }
    unmade_many { fr: "{n} images non faites", en: "{n} images not made" }
    /// Images an agent showed the user (`show_image`), and those it could not show.
    shown_one { fr: "1 image montrée", en: "1 image shown" }
    shown_many { fr: "{n} images montrées", en: "{n} images shown" }
    unshown_one { fr: "1 image non montrée", en: "1 image not shown" }
    unshown_many { fr: "{n} images non montrées", en: "{n} images not shown" }
    agents_one { fr: "1 sous-agent", en: "1 subagent" }
    agents_many { fr: "{n} sous-agents", en: "{n} subagents" }
    started_one { fr: "1 conversation lancée", en: "1 chat started" }
    started_many { fr: "{n} conversations lancées", en: "{n} chats started" }
    wrote_one { fr: "1 message à une conversation", en: "1 message to a chat" }
    wrote_many { fr: "{n} messages à des conversations", en: "{n} messages to chats" }
    posted_one { fr: "1 message dans le salon", en: "1 message in the room" }
    posted_many { fr: "{n} messages dans le salon", en: "{n} messages in the room" }
    memory_seen { fr: "mémoire consultée", en: "memory looked up" }
    list_kept { fr: "liste de tâches tenue à jour", en: "task list kept" }
    memory_once { fr: "Mémoire consultée", en: "Memory looked up" }
    memory_steps { fr: "Mémoire consultée en {n} étapes", en: "Memory looked up in {n} steps" }
    others_one { fr: "1 autre outil", en: "1 other tool" }
    others_many { fr: "{n} autres outils", en: "{n} other tools" }
    running_one { fr: "1 en cours", en: "1 running" }
    running_many { fr: "{n} en cours", en: "{n} running" }
    interrupted_one { fr: "1 interrompu", en: "1 interrupted" }
    interrupted_many { fr: "{n} interrompus", en: "{n} interrupted" }
    /// One call, unfolded: what it did, then on what.
    act_read { fr: "Lecture", en: "Read" }
    act_change { fr: "Modification", en: "Change" }
    act_command { fr: "Commande", en: "Command" }
    act_search { fr: "Recherche", en: "Search" }
    act_web { fr: "Web", en: "Web" }
    act_image { fr: "Image", en: "Image" }
    act_shown_one { fr: "Image montrée", en: "Image shown" }
    act_shown_many { fr: "Images montrées", en: "Images shown" }
    /// Before the path of an image a call made, under the steps' line.
    image_kept { fr: "Image : ", en: "Image: " }
    act_memory { fr: "Mémoire", en: "Memory" }
    act_list { fr: "Liste de tâches", en: "Task list" }
    act_agent { fr: "Sous-agent", en: "Subagent" }
    act_started { fr: "Conversation lancée", en: "Chat started" }
    act_wrote { fr: "Message à une conversation", en: "Message to a chat" }
    act_posted { fr: "Message dans le salon", en: "Message in the room" }
    act_chats { fr: "Conversations lues", en: "Chats read" }
    act_on { fr: "{what} : {on}", en: "{what}: {on}" }
    act_running { fr: "{act} (en cours)", en: "{act} (running)" }
    // Nouns, not participles: the act before them is a reading, a command, a sub-agent.
    act_interrupted { fr: "{act} (interruption)", en: "{act} (interrupted)" }
    act_declined { fr: "{act} (refus)", en: "{act} (declined)" }
    act_answered { fr: "{act} (refus : tu as répondu par un message)", en: "{act} (declined: you answered with a message)" }
    act_failed { fr: "{act} (échec)", en: "{act} (failed)" }
    tool_details_show { fr: "Afficher les détails de l'outil", en: "Show tool details" }
    tool_details_hide { fr: "Masquer les détails de l'outil", en: "Hide tool details" }
    tool_input { fr: "Entrée", en: "Input" }
    tool_output { fr: "Sortie", en: "Output" }
    changes_more { fr: "… {n} lignes de plus", en: "… {n} more lines" }
    /// The pages a web search read past those shown under its line.
    sources_more_one { fr: "et 1 autre page", en: "and 1 more page" }
    sources_more_many { fr: "et {n} autres pages", en: "and {n} more pages" }
    /// A turn cut when a1pa closed, resumed after its note (`resume`).
    resumed { fr: RESUMED_FR, en: RESUMED_EN }
    /// A turn cut when a1pa closed, left as it was (`resume::CUT`).
    cut_turn { fr: CUT_FR, en: CUT_EN }
}

const RESUMED_FR: &str = "Le tour a été coupé par la fermeture d'a1pa : il reprend ici.";
const RESUMED_EN: &str = "The turn was cut short when a1pa closed: it goes on here.";
const CUT_FR: &str = "Le tour a été coupé par la fermeture d'a1pa.";
const CUT_EN: &str = "The turn was cut short when a1pa closed.";

/// The quiet lines of a turn cut when a1pa closed, by name in French and in English: the
/// phone's page gets them with its own texts (`phone::web`), the same words as here.
pub const CUT_LINES: [(&str, &str, &str); 2] = [
    ("resumed", RESUMED_FR, RESUMED_EN),
    ("cut_turn", CUT_FR, CUT_EN),
];

/// The folded line of a turn's calls: what was done, then what still runs (`live`: the turn is
/// at work), or was cut short. Steps that only opened the memory keep its own line.
pub fn activity_line(a: &Activity, live: bool) -> String {
    if a.only_memory() {
        return match a.memory {
            1 => memory_once().to_string(),
            n => memory_steps().replace("{n}", &n.to_string()),
        };
    }
    let count = |n: usize, one: fn() -> &'static str, many: fn() -> &'static str| {
        // Each part is a short phrase of its own (a count in it), joined below.
        match n {
            0 => None,
            1 => Some(one().to_string()),
            n => Some(many().replace("{n}", &n.to_string())),
        }
    };
    let parts = [
        count(a.files_read(), files_read_one, files_read_many),
        count(a.files_changed(), files_changed_one, files_changed_many),
        count(a.refused, refused_one, refused_many),
        count(a.not_run, not_run_one, not_run_many),
        count(a.commands, commands_one, commands_many),
        count(a.searches, searches_one, searches_many),
        count(a.web, web_one, web_many),
        count(a.images, images_one, images_many),
        count(a.unmade, unmade_one, unmade_many),
        count(a.shown_images(), shown_one, shown_many),
        count(a.unshown, unshown_one, unshown_many),
        count(a.agents, agents_one, agents_many),
        count(a.started, started_one, started_many),
        count(a.wrote, wrote_one, wrote_many),
        count(a.posted, posted_one, posted_many),
        (a.memory > 0).then(|| memory_seen().to_string()),
        count(a.other, others_one, others_many),
        (a.lists > 0).then(|| list_kept().to_string()),
        if live {
            count(a.running(), running_one, running_many)
        } else {
            count(a.running(), interrupted_one, interrupted_many)
        },
    ];
    // One line, built once per folded row drawn.
    let line = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
    capitalized(line)
}

/// One call, unfolded: what it did and on what (a path, a command, a query).
pub fn act_line(act: &Act) -> String {
    // The line owns its text: drawn after this borrow of the act.
    let (what, on) = match act {
        Act::Read(path) => (act_read(), path.clone()),
        Act::Change(paths) => (act_change(), paths.join(", ")),
        Act::Command(command) => (act_command(), command.clone()),
        Act::Search(pattern) => (act_search(), pattern.clone()),
        Act::Web(query) => (act_web(), query.clone()),
        Act::Image(prompt) => (act_image(), prompt.clone()),
        // Its files, by name: its line shows under its images already.
        Act::Show { files, .. } => match files.len() {
            1 => (act_shown_one(), files.join(", ")),
            _ => (act_shown_many(), files.join(", ")),
        },
        Act::Memory => return act_memory().to_string(),
        Act::List => return act_list().to_string(),
        Act::Agent(task) => (act_agent(), task.clone()),
        Act::Chat(super::Chats::Start, title) => (act_started(), title.clone()),
        // A message's first line: what it asks, without its whole length.
        Act::Chat(super::Chats::Write, words) => {
            (act_wrote(), words.lines().next().unwrap_or("").to_string())
        }
        Act::Chat(super::Chats::Post, words) => {
            (act_posted(), words.lines().next().unwrap_or("").to_string())
        }
        Act::Chat(super::Chats::Look, _) => return act_chats().to_string(),
        Act::Other(name) => return name.clone(),
    };
    if on.is_empty() {
        what.to_string()
    } else {
        act_on().replace("{what}", what).replace("{on}", &on)
    }
}

/// `line` with its first letter as a capital.
fn capitalized(line: String) -> String {
    let mut chars = line.chars();
    match chars.next() {
        Some(c) if c.is_lowercase() => c.to_uppercase().chain(chars).collect(),
        _ => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In English, the language the engine's texts answer in until one is set.
    #[test]
    fn a_coding_turn_reads_in_one_line() {
        let mut a = Activity::default();
        for (call, done) in [
            (r#"Read {"file_path":"a.rs"}"#, true),
            (r#"Read {"file_path":"b.rs"}"#, true),
            (r#"Edit {"file_path":"a.rs"}"#, true),
            (r#"Bash {"command":"cargo test"}"#, true),
            (r#"Bash {"command":"cargo build"}"#, false),
        ] {
            a.call(call);
            if done {
                a.result("ok");
            }
        }
        assert_eq!(
            activity_line(&a, true),
            "2 files read, 1 file changed, 1 command, 1 running"
        );
        assert!(
            activity_line(&a, false).ends_with("1 interrupted"),
            "a turn no longer at work"
        );
        let mut memory = Activity::default();
        memory.call(r#"recall {"id":1}"#);
        memory.result("ok");
        memory.call(r#"Grep {"pattern":"x"}"#);
        memory.result("ok");
        assert_eq!(activity_line(&memory, false), "1 search, memory looked up");
        // A post in the room is said as one, not as a message to a chat.
        let mut room = Activity::default();
        room.call(r#"room_post {"text":"@plan ok\nmore"}"#);
        room.result("Posted in room \"Team\".");
        assert_eq!(activity_line(&room, false), "1 message in the room");
        assert_eq!(
            act_line(&super::super::act(r#"room_post {"text":"@plan ok\nmore"}"#)),
            "Message in the room: @plan ok"
        );
    }

    #[test]
    fn both_languages_carry_the_same_placeholders() {
        fn holes(s: &str) -> Vec<&str> {
            let mut v: Vec<&str> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h))
                .collect();
            v.sort_unstable();
            v
        }
        for (name, fr, en) in ALL {
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}: placeholders differ");
        }
    }
}
