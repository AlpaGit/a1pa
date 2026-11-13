//! The words of the agents' processes, in French and in English (AGENTS.md §9), the same in the
//! window and the terminal.

/// What finds the page in a palette, besides its name: words in French and in English, without
/// accents (as the palettes fold what is typed).
pub const FOUND_BY: &str = "processus process programmes programs memoire memory ram processeur cpu arreter stop tuer kill serveur server build machine pression pressure";

crate::texts! {
    /// The page's name: its title, the palette's entry, the terminal's dialog.
    title { fr: "Processus des agents", en: "Agents' processes" }
    /// No conversation has a process running.
    none {
        fr: "Aucun processus lancé par les agents ne tourne.",
        en: "No process the agents started is running.",
    }
    /// Under it: what would show there.
    none_hint {
        fr: "Ce que lancent les agents de code (le CLI, un serveur, un build, un shell) s'affiche ici, par conversation.",
        en: "What coding agents start (their CLI, a server, a build, a shell) shows here, by conversation.",
    }
    /// The first read has not come yet.
    reading { fr: "Lecture des processus…", en: "Reading the processes…" }
    /// A conversation's gesture: its turn stopped, then all its agents started.
    end { fr: "Arrêter les processus", en: "Stop the processes" }
    /// The terminal dialog's keys, at its foot.
    keys {
        fr: "Entrée arrête les processus de la conversation choisie",
        en: "Enter stops the processes of the conversation picked",
    }
    /// The same in the palette, for the conversation shown.
    end_shown {
        fr: "Arrêter les processus de cette conversation",
        en: "Stop this conversation's processes",
    }
    /// A conversation's head: how many processes, and the memory they hold together.
    count_one { fr: "1 processus, {memory}", en: "1 process, {memory}" }
    count_many { fr: "{n} processus, {memory}", en: "{n} processes, {memory}" }
    /// A process's share of one processor since the last look.
    cpu { fr: "{n}\u{a0}%", en: "{n}%" }
    /// The machine's memory in use, at the page's head.
    load { fr: "Mémoire de la machine utilisée à {load}\u{a0}%", en: "Machine memory {load}% used" }
    /// The same under the composer and on the terminal's status line, only from `PRESSED` up.
    pressed {
        fr: "Mémoire de la machine presque pleine ({load}\u{a0}%)",
        en: "Machine memory almost full ({load}%)",
    }
}

/// What the line under the composer and the terminal's status line say of the machine's
/// memory: only from `PRESSED` up.
pub fn pressed_line(load: Option<u8>) -> Option<String> {
    load.filter(|l| *l >= super::PRESSED)
        // Allocated: the line, once a drawing that shows it.
        .map(|l| pressed().replace("{load}", &l.to_string()))
}

/// The machine's memory in use, at the head of the page and the dialog (None: unread).
pub fn load_line(load: Option<u8>) -> Option<String> {
    // Allocated: the line, once a drawing.
    load.map(|l| self::load().replace("{load}", &l.to_string()))
}

/// A process's share of one processor in words; nothing for the first look at it.
pub fn cpu_of(share: Option<u32>) -> String {
    // Allocated: a few characters, once a row drawn.
    share.map_or_else(String::new, |n| cpu().replace("{n}", &n.to_string()))
}

/// A conversation's head: its processes counted, and the memory they hold together.
pub fn count(n: usize, memory: u64) -> String {
    let memory = crate::tally::said::bytes(memory);
    match n {
        1 => count_one().replace("{memory}", &memory),
        n => count_many()
            .replace("{n}", &n.to_string())
            .replace("{memory}", &memory),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_languages_carry_the_same_placeholders() {
        let holes = |s: &str| {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect();
            v.sort();
            v
        };
        for (name, fr, en) in super::ALL {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
