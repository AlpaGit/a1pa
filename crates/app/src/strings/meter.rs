//! The texts of the machine's meter at the foot of the list (`crate::meter`), in French and in
//! English (AGENTS.md §9), and its sizes of memory.

use alpaa_engine::lang::{self, Lang};

alpaa_engine::texts! {
    /// Under the list, over each curve: the names everyone knows, the same in both languages,
    /// short enough for the narrowest list.
    meter_processor_short { fr: "CPU", en: "CPU" }
    meter_memory_short { fr: "RAM", en: "RAM" }
    /// The card: what each curve is, then what it is made of.
    meter_processor { fr: "Processeur", en: "Processor" }
    meter_memory { fr: "Mémoire", en: "Memory" }
    /// The same from 90 % up.
    meter_processor_pressed { fr: "Processeur très sollicité", en: "Processor very busy" }
    meter_memory_pressed { fr: "Mémoire presque pleine", en: "Memory almost full" }
    meter_cores { fr: "Cœurs logiques", en: "Logical cores" }
    meter_used { fr: "Utilisée", en: "Used" }
    meter_agents { fr: "Agents d'a1pa", en: "a1pa's agents" }
    /// A figure not read yet.
    meter_unread { fr: "…", en: "…" }
    /// The card's last line: what a click on the meter does.
    meter_opens { fr: "Un clic montre les processus des agents.", en: "A click shows the agents' processes." }
    meter_used_of { fr: "{used} sur {total} Go", en: "{used} of {total} GB" }
    /// The settings' row.
    meter_setting { fr: "Processeur et mémoire", en: "Processor and memory" }
    meter_setting_body {
        fr: "Ce que la machine utilise, en direct, au bas de la liste.",
        en: "What the machine uses, live, at the foot of the list.",
    }
    /// The palette, shown or hidden.
    meter_hide { fr: "Masquer le processeur et la mémoire du bas de la liste", en: "Hide the processor and memory at the foot of the list" }
    meter_show { fr: "Afficher le processeur et la mémoire au bas de la liste", en: "Show the processor and memory at the foot of the list" }
    /// The shortcuts' page: the same action, whatever its state.
    meter_toggle { fr: "Afficher ou masquer le processeur et la mémoire", en: "Show or hide the processor and memory" }
    /// The notice, once hidden.
    meter_hidden { fr: "Processeur et mémoire masqués", en: "Processor and memory hidden" }
}

/// What finds the palette's entry, besides its name.
pub const METER_FOUND_BY: &str =
    "machine processeur cpu memoire memory ram processor jauge gauge courbe usage charge load";

/// The bytes of a gigabyte of memory, as a machine's is sold and its system says it (a disk's
/// is 10^9).
const GIB: u64 = 1 << 30;

/// Gigabytes of memory with one decimal, none when it is a whole number.
fn gib(l: Lang, bytes: u64) -> String {
    // A few hundred at most: exact enough for one decimal.
    let text = super::decimal_in(l, bytes as f64 / GIB as f64, 1);
    match text.strip_suffix(".0").or(text.strip_suffix(",0")) {
        Some(whole) => whole.to_string(),
        None => text,
    }
}

/// The memory in use, of the machine's: `41,2 sur 63,9 Go`.
pub fn used_of(used: u64, total: u64) -> String {
    let l = lang::current();
    meter_used_of()
        .replace("{used}", &gib(l, used))
        .replace("{total}", &gib(l, total))
}

/// A size of memory: `3,9 Go`, `412 Mo`.
pub fn memory_size(bytes: u64) -> String {
    let l = lang::current();
    let (large, small) = match l {
        Lang::Fr => ("Go", "Mo"),
        Lang::En => ("GB", "MB"),
    };
    match bytes >= GIB {
        true => format!("{} {large}", gib(l, bytes)),
        false => format!("{} {small}", bytes >> 20),
    }
}
