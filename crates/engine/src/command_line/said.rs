//! The command line's words, in French and in English (AGENTS.md §9), in the interface's
//! language as the settings or the system choose it.

crate::texts! {
    /// How to use it, after a line not taken.
    usage {
        fr: "Usage :\n  a1pa-tui run \"message\" [-m connecteur/modèle] [-f dossier]... [-p agent|préréglage] [--no-wait | --wait] [--json]\n      Une nouvelle conversation dans le dossier courant (ou ceux de -f), puis sa réponse.\n  a1pa-tui send [<id> | -c <id>] \"message\" [--no-wait | --wait] [--json]\n      Un message à une conversation, puis sa réponse ; sans id, comme run.\n  a1pa-tui ls [--json]\n      Les conversations, la plus récente d'abord.\n  a1pa-tui wait <id> [--json]\n      Attend que la conversation soit au repos, puis sa dernière réponse.\n  a1pa-tui logs <id> [-n nombre] [--json]\n      Ses derniers messages (20 sans -n).\n  a1pa-tui debug [--json]\n      État numérique du moteur en cours, sans contenu des messages ni lancement.\n  a1pa-tui stop <id>\n      Arrête son tour.\n  a1pa-tui export-all <dossier> [-c <id>]... [--header-only] [--json]\n      Tout ce qu'a1pa garde, hors corbeille, écrit dans ce dossier pour un autre programme ; relancé, il n'écrit que ce qui a changé.\n  a1pa-tui hand-over [--now | --cancel | --look] [--open programme]... [--back programme]... [--json]\n      Confie le travail d'a1pa à une autre application : rien de neuf ne commence, ce qui travaille finit (--now : s'arrête), puis a1pa se ferme et le reste. --look dit ce qui travaille, sans rien retenir.\n  a1pa-tui take-back [--went-on fichier | --without-paseo] [--json]\n      Le redemande à l'autre application, démarrée pour cela si besoin, puis rouvre a1pa. --went-on : elle s'est arrêtée, voici ce qu'elle a fait. --without-paseo : elle ne démarre plus ; ce qu'elle a fait depuis manquera ici, ou sera refait.\nUn message qui commence par un tiret suit --. Noms longs : --model, --folder, --preset, --conversation, --tail.",
        en: "Usage:\n  a1pa-tui run \"message\" [-m connector/model] [-f folder]... [-p agent|preset] [--no-wait | --wait] [--json]\n      A new conversation in the current folder (or those of -f), then its reply.\n  a1pa-tui send [<id> | -c <id>] \"message\" [--no-wait | --wait] [--json]\n      A message to a conversation, then its reply; without an id, as run.\n  a1pa-tui ls [--json]\n      The conversations, the most recent first.\n  a1pa-tui wait <id> [--json]\n      Waits for the conversation to rest, then its last reply.\n  a1pa-tui logs <id> [-n count] [--json]\n      Its last messages (20 without -n).\n  a1pa-tui debug [--json]\n      Numeric state of the running engine, without message content or starting it.\n  a1pa-tui stop <id>\n      Stops its turn.\n  a1pa-tui export-all <folder> [-c <id>]... [--header-only] [--json]\n      All that a1pa keeps, out of the trash, written to this folder for another program; run again, it writes only what changed.\n  a1pa-tui hand-over [--now | --cancel | --look] [--open program]... [--back program]... [--json]\n      Gives a1pa's work to another app: nothing new begins, what works ends (--now: stops), then a1pa quits and stays closed. --look says what works, holding nothing.\n  a1pa-tui take-back [--went-on file | --without-paseo] [--json]\n      Asks the other app for it, started for that if need be, then opens a1pa. --went-on: it stopped, here is what it did. --without-paseo: it no longer starts; what it did since is missing here, or done again.\nA message that starts with a dash goes after --. Long names: --model, --folder, --preset, --conversation, --tail.",
    }
    /// `--help`, after the usage: what the commands do with no a1pa running, Ctrl+C, and from an
    /// agent's shell.
    help_notes {
        fr: "Chaque commande répond sur sa sortie et se termine ; --json la donne en JSON. Code de sortie : 0 fait, 1 pas pu, 2 ligne mal formée.\nSans a1pa ouvert, run, send, wait et stop le lancent en arrière-plan, avec son icône pour l'ouvrir ou le quitter ; ls et logs lisent ce qui est sur cet ordinateur sans rien lancer.\nCtrl+C sur une commande qui attend arrête l'attente, jamais le tour : wait <id> la reprend.\n-p prend un agent tout fait (explorer, planner, reviewer, worker), son modèle trouvé au lancement parmi les connecteurs, ou un préréglage.\n\nDepuis le shell d'un agent qu'a1pa a lancé (A1PA_CONVERSATION y est posé), tout est dit en anglais, rien ne lance a1pa, et tout appartient à sa conversation : run lance une conversation enfant et rend son id tout de suite, son rapport revenant à l'agent comme un message ; send écrit à une autre conversation, et sa prochaine réponse revient de même ; stop arrête une autre conversation, jamais la sienne ; run --wait et wait <id> attendent qu'elle soit au repos, puis écrivent sa dernière réponse (attendre sa propre conversation ou l'une de celles qui l'ont lancée est refusé).",
        en: "Each command answers on its output and ends; --json gives the answer as JSON. Exit code: 0 done, 1 could not, 2 a line not taken.\nWith no a1pa open, run, send, wait and stop start it in the background, with its icon to open or quit it; ls and logs read what is on this computer without starting anything.\nCtrl+C on a command that waits stops the wait, never the turn: wait <id> takes it up again.\n-p takes a ready-made agent (explorer, planner, reviewer, worker), its model found at the start among the connectors, or a preset.\n\nFrom the shell of an agent a1pa started (A1PA_CONVERSATION is set there), everything is said in English, nothing starts a1pa, and everything belongs to the agent's conversation: run starts a child chat and prints its id at once, its report coming back to the agent as a message; send writes to another chat, whose next reply comes back the same way; stop stops another chat, never its own; run --wait and wait <id> wait until it rests, then print its last reply (waiting on its own chat, or on one that started it, is refused).",
    }
    /// An export done: its folder, the conversations it holds, those written now and the
    /// messages in them.
    exported {
        fr: "{folder} : {all} conversations, {written} écrites maintenant ({messages} messages).",
        en: "{folder}: {all} conversations, {written} written now ({messages} messages).",
    }
    /// Another app has the work (`hand-over`), or a1pa was started while it does.
    moved {
        fr: "Le travail d'a1pa se fait maintenant dans une autre application. a1pa-tui take-back le lui redemande.",
        en: "a1pa's work is done in another app now. a1pa-tui take-back asks it for the work back.",
    }
    /// The other app was asked for the work, and did not give it.
    back_from_there {
        fr: "Paseo n'a pas pu rendre le travail. Démarre-le et regarde ce qu'il dit (Passer d'a1pa à Paseo). S'il ne démarre plus : a1pa-tui take-back --without-paseo. Ce qu'il a fait depuis manquera alors ici, ou sera refait.",
        en: "Paseo could not give the work back. Start it and see what it says (Move from a1pa to Paseo). If it no longer starts: a1pa-tui take-back --without-paseo. What it did since is then missing here, or done again.",
    }
    back_held {
        fr: "Paseo travaille, ou rend le travail en ce moment : a1pa ne peut pas reprendre sans lui.",
        en: "Paseo is at work, or giving the work back right now: a1pa cannot take it without Paseo.",
    }
    back_alone {
        fr: "a1pa a repris son travail sans Paseo. Ce qui s'est dit là-bas n'est pas ici, et ce qui y a été fait peut être refait : vérifie avant de relancer une action importante.",
        en: "a1pa took its work back without Paseo. What was said there is not here, and what was done there may be done again: check before an action that matters runs again.",
    }
    still_leaving {
        fr: "a1pa ne commence plus rien, et se fermera une fois les fenêtres de ses agents fermées.",
        en: "a1pa begins nothing more, and quits once its agents' windows are closed.",
    }
    released { fr: "a1pa continue comme avant.", en: "a1pa goes on as before." }
    back { fr: "a1pa a repris son travail.", en: "a1pa took its work back." }
    unknown_command { fr: "Commande inconnue : {arg}", en: "Unknown command: {arg}" }
    unknown_option { fr: "Option inconnue : {arg}", en: "Unknown option: {arg}" }
    needs { fr: "Il manque : {arg}", en: "Missing: {arg}" }
    extra_words { fr: "Mots en trop : {arg}", en: "Too many words: {arg}" }
    option_not_here { fr: "{arg} ne va pas avec cette commande.", en: "{arg} does not go with this command." }
    needs_value { fr: "{arg} attend une valeur.", en: "{arg} needs a value." }
    model_form {
        fr: "Un modèle s'écrit connecteur/modèle (comme le sélecteur les nomme) : {arg}",
        en: "A model is written connector/model (as the picker names them): {arg}",
    }
    tail_number { fr: "--tail attend un nombre : {arg}", en: "--tail needs a number: {arg}" }
    /// No a1pa could be reached, even the one started for the command, or the one it spoke to
    /// left and none took its place.
    not_reached {
        fr: "a1pa ne répond pas sur cette machine : réessaie dans un instant.",
        en: "a1pa is not answering on this computer: try again in a moment.",
    }
    /// The user quit a1pa while a command waited (`Out::QuitByUser`): it stops there.
    quit_by_user {
        fr: "a1pa a été quitté : la commande s'arrête là. La conversation reprendra quand a1pa sera rouvert.",
        en: "a1pa was quit: the command stops here. The conversation goes on once a1pa is open again.",
    }
    other_build {
        fr: "L'a1pa ouvert sur cette machine est une autre version ({arg}) : la commande marche une fois qu'il a redémarré sur celle-ci.",
        en: "The a1pa open on this computer is another version ({arg}): the command works once it restarts on this one.",
    }
    no_conversation { fr: "Aucune conversation {arg}.", en: "No conversation {arg}." }
    not_started { fr: "La conversation n'a pas pu commencer : réessaie.", en: "The conversation could not start: try again." }
    no_answer { fr: "a1pa n'a pas répondu à temps : réessaie.", en: "a1pa did not answer in time: try again." }
    /// A model no connector offers, then those that a1pa knows (`connector/model, …`).
    no_model {
        fr: "Aucun modèle {arg}. Les modèles : {models}",
        en: "No model {arg}. The models: {models}",
    }
    no_models { fr: "Aucun modèle {arg} : aucun connecteur n'est réglé.", en: "No model {arg}: no connector is set up." }
    /// `-p` names no ready-made agent nor preset: the agents, then the presets the settings hold.
    no_agent {
        fr: "Aucun agent ni préréglage {arg}. Les agents : {agents}.",
        en: "No agent or preset {arg}. The agents: {agents}.",
    }
    no_agent_presets {
        fr: "Aucun agent ni préréglage {arg}. Les agents : {agents}. Les préréglages : {presets}.",
        en: "No agent or preset {arg}. The agents: {agents}. The presets: {presets}.",
    }
    /// On the error output, as a waited command starts: the conversation it waits on.
    waits_on { fr: "Conversation {arg}", en: "Conversation {arg}" }
    /// A room: no turn begins there, the command does not wait.
    room_no_turn {
        fr: "Envoyé dans le salon {arg} : aucun tour n'y commence.",
        en: "Sent to room {arg}: no turn begins there.",
    }
    /// From an agent's shell, the engine that launched it was not reached (no host is started
    /// from there): its sandbox may keep it from the local loop.
    agent_not_reached {
        fr: "a1pa n'est pas joignable depuis ce shell : son bac à sable l'empêche peut-être de joindre la boucle locale. Les outils start_chat, message_chat et stop_chat font la même chose.",
        en: "a1pa cannot be reached from this shell: its sandbox may keep it from the local loop. The start_chat, message_chat and stop_chat tools do the same.",
    }
    /// From an agent's shell, a wait on its own conversation or one that started it.
    waits_on_itself {
        fr: "Cette conversation est la tienne ou l'une de celles qui l'ont lancée : elle ne sera au repos qu'après cette commande. N'attends pas : finis ton tour, son rapport te reviendra.",
        en: "That chat is yours or one that started yours: it rests only once this command ends. Don't wait for it: end your turn, its report reaches you.",
    }
    /// The host left while a turn waited for the user: no host is started again (it would ask
    /// anew and leave again); a1pa, opened, asks it.
    open_to_answer {
        fr: "a1pa s'est fermé pendant que la conversation attendait ta réponse : ouvre a1pa pour répondre.",
        en: "a1pa closed while the conversation waited for your answer: open a1pa to answer.",
    }
    /// At rest, work left in the background still runs.
    background_runs {
        fr: "Du travail tourne encore en arrière-plan : sa fin ouvrira un autre tour.",
        en: "Work still runs in the background: its end opens another turn.",
    }
    /// A message the command sent that never reached the journal.
    not_sent {
        fr: "Le message n'est pas parti : un arrêt l'a rendu au brouillon de la conversation.",
        en: "The message did not go: a stop gave it back to the conversation's draft.",
    }
    /// While a turn waits on its own (a usage limit, an outage), on the error output.
    waiting { fr: "Le tour attend de redemander tout seul…", en: "The turn waits to ask again on its own…" }
    /// While a turn waits on the user (an approval), on the error output.
    waits_user {
        fr: "Le tour attend ta réponse dans a1pa (fenêtre, terminal ou téléphone)…",
        en: "The turn waits for your answer in a1pa (window, terminal or phone)…",
    }
    /// The states of `ls`.
    state_working { fr: "au travail", en: "working" }
    state_waits { fr: "attend ta réponse", en: "waits for you" }
    state_waiting { fr: "attend de redemander", en: "waits to ask again" }
    state_rest { fr: "au repos", en: "at rest" }
    state_room { fr: "salon", en: "room" }
    untitled { fr: "(sans titre)", en: "(untitled)" }
    no_reply { fr: "(aucune réponse)", en: "(no reply)" }
    none_yet { fr: "Aucune conversation.", en: "No conversation." }
}

#[cfg(test)]
mod tests {
    /// Both languages carry the same holes in each text.
    #[test]
    fn each_text_has_the_same_holes_in_both_languages() {
        fn holes(s: &str) -> Vec<&str> {
            let mut v: Vec<&str> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h))
                .collect();
            v.sort_unstable();
            v
        }
        for (name, fr, en) in super::ALL {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
