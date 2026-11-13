//! The action in words, in French and in English (AGENTS.md §9), the same in every interface.

use super::{Found, Refused};

macro_rules! said {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match crate::lang::current() {
                    crate::lang::Lang::Fr => $fr,
                    crate::lang::Lang::En => $en,
                }
            }
        )*

        #[cfg(test)]
        pub(super) const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

said! {
    /// The action, in the palette and the folder's menu.
    optimize { fr: "Optimiser les instructions", en: "Optimize instructions" }
    /// The action on another agent than the first, `{agent}` its model and connector.
    optimize_with {
        fr: "Optimiser les instructions avec {agent}",
        en: "Optimize instructions with {agent}",
    }
    /// Said under the composer while the files are kept and the work's conversation made.
    optimize_starting { fr: "Préparation des fichiers…", en: "Preparing the files…" }
    /// Several puts back in the window's notice.
    optimize_undone_many { fr: "Fichiers remis", en: "Files put back" }
    /// The work's conversation, `{file}` the largest instruction file's name.
    optimize_title { fr: "Optimiser {file}", en: "Optimize {file}" }
    /// What the files weigh, `{file}` the largest one, `{size}` its size, `{tokens}` about its
    /// tokens.
    optimize_weight {
        fr: "{file}, {size}, environ {tokens} tokens par session",
        en: "{file}, {size}, about {tokens} tokens a session",
    }
    /// The action offering itself for a file too large, `{file}` its name, `{size}` its size,
    /// `{key}` the key of the palette that holds it.
    optimize_offer_big {
        fr: "{file} pèse {size} : {key} pour l'optimiser",
        en: "{file} weighs {size}: {key} to optimize it",
    }
    /// The same for a file that grows fast.
    optimize_offer_growing {
        fr: "{file} grossit vite ({size}) : {key} pour l'optimiser",
        en: "{file} grows fast ({size}): {key} to optimize it",
    }
    /// The same for a file optimized before that grew by a fifth since.
    optimize_offer_grown {
        fr: "{file} a regrossi ({size}) : {key} pour l'optimiser",
        en: "{file} grew again ({size}): {key} to optimize it",
    }
    /// Between what putting back did and the files left, as each language writes it.
    optimize_then { fr: " ; ", en: "; " }
    /// Putting the files back as they were before the work.
    optimize_undo { fr: "Rendre les fichiers d'avant", en: "Put the files back as they were" }
    /// Said once they are, `{n}` how many changed.
    optimize_undone {
        fr: "Fichiers d'avant remis ({n})",
        en: "Files put back as they were ({n})",
    }
    /// After it, `{n}` files changed since the work, left as they are.
    optimize_left {
        fr: "{n} changés depuis, laissés",
        en: "{n} changed since, left as they are",
    }
    /// Nothing to put back: the files are as they were.
    optimize_same {
        fr: "Les fichiers sont déjà comme avant",
        en: "The files are as they were already",
    }
    /// `{why}`: the system's words.
    optimize_kept {
        fr: "Le découpage a échoué ({why}) : « Rendre les fichiers d'avant » dans sa conversation les remet",
        en: "The split failed ({why}): \"Put the files back as they were\" in its conversation restores them",
    }
    optimize_busy {
        fr: "Une optimisation commence déjà dans ce dossier",
        en: "An optimization is starting in this folder already",
    }
    /// `{why}`: the system's words.
    optimize_write {
        fr: "Un fichier n'a pas pu être écrit, rien n'a changé : {why}",
        en: "A file could not be written, nothing changed: {why}",
    }
    optimize_no_folder {
        fr: "Lie d'abord un dossier à cette conversation",
        en: "Link a folder to this conversation first",
    }
    optimize_no_file {
        fr: "Aucun fichier d'instructions dans les dossiers de cette conversation",
        en: "No instruction file in this conversation's folders",
    }
    optimize_no_agent {
        fr: "Il faut un agent de code : un compte Claude ou ChatGPT, ou un agent",
        en: "This needs a coding agent: a Claude or ChatGPT account, or an agent",
    }
    /// `{why}`: the system's words.
    optimize_disk {
        fr: "Les fichiers n'ont pas pu être gardés : {why}",
        en: "The files could not be kept: {why}",
    }
    optimize_nothing_kept {
        fr: "Rien n'est gardé pour cette conversation",
        en: "Nothing is kept for this conversation",
    }
}

/// Why the action did nothing, in a line; None: nothing to say (a gesture asked again of a new
/// host).
pub fn refused(r: &Refused) -> Option<String> {
    // Owned: the line is drawn where it is made.
    Some(match r {
        Refused::NoFolder => optimize_no_folder().to_string(),
        Refused::NoFile => optimize_no_file().to_string(),
        Refused::NoAgent => optimize_no_agent().to_string(),
        Refused::Disk(why) => optimize_disk().replace("{why}", why),
        Refused::Write(why) => optimize_write().replace("{why}", why),
        Refused::Busy => optimize_busy().to_string(),
        Refused::Kept(why) => optimize_kept().replace("{why}", why),
        Refused::NothingKept => optimize_nothing_kept().to_string(),
        Refused::Again => return None,
    })
}

/// What putting the files back did, in a line.
pub fn undone(u: &super::Undone) -> String {
    if u.put == 0 && u.left == 0 {
        return optimize_same().to_string();
    }
    // Allocated: the line, once per gesture.
    let mut line = optimize_undone().replace("{n}", &u.put.to_string());
    if u.left > 0 {
        line.push_str(optimize_then());
        line.push_str(&optimize_left().replace("{n}", &u.left.to_string()));
    }
    line
}

/// What `file` weighs, in a line: its name, its size, about its tokens a session; the units
/// as the window writes them (`1,5 Ko`, `12,5 k`).
pub fn weight(file: &Found) -> String {
    optimize_weight()
        .replace("{file}", name(file))
        .replace("{size}", &size(file.bytes))
        .replace("{tokens}", &count(file.tokens()))
}

/// The quiet line where the action offers itself (`Instructions::offered`), `key` the key of the
/// palette that holds it: a file too large, else one that grows (fast, or by a fifth since its
/// optimization); None: nothing to offer (no file, no coding agent, or a work's own
/// conversation, whose files are kept).
pub fn offer(i: &super::Instructions, key: &str) -> Option<String> {
    if i.agents.is_empty() || i.kept {
        return None;
    }
    let (words, file) = match (i.too_big(), &i.growing) {
        (Some(big), _) => (optimize_offer_big(), big),
        (None, Some(grown)) if grown.is_among(&i.settled) => (optimize_offer_grown(), grown),
        (None, Some(growing)) => (optimize_offer_growing(), growing),
        (None, None) => return None,
    };
    // Allocated: the line, made where it is drawn (a short line, once per frame of the status
    // line that shows it).
    Some(
        words
            .replace("{file}", name(file))
            .replace("{size}", &size(file.bytes))
            .replace("{key}", key),
    )
}

/// The same, short, where a menu has little room beside the action's words: its size.
pub fn weight_short(file: &Found) -> String {
    size(file.bytes)
}

fn name(file: &Found) -> &str {
    file.rel.rsplit('/').next().unwrap_or(&file.rel)
}

fn fr() -> bool {
    crate::lang::current() == crate::lang::Lang::Fr
}

/// A number with its decimal, as each language writes it.
fn decimal(x: f64) -> String {
    // Allocated: a few characters, once per line.
    match fr() {
        true => format!("{x:.1}").replace('.', ","),
        false => format!("{x:.1}"),
    }
}

/// A size in bytes, as people read it.
fn size(bytes: u64) -> String {
    let fr = fr();
    // Allocated: a few characters, once per line.
    match bytes {
        n @ 0..1_000 => format!("{n} {}", if fr { "o" } else { "B" }),
        n @ 1_000..1_000_000 => format!(
            "{} {}",
            decimal(n as f64 / 1e3),
            if fr { "Ko" } else { "KB" }
        ),
        n => format!(
            "{} {}",
            decimal(n as f64 / 1e6),
            if fr { "Mo" } else { "MB" }
        ),
    }
}

/// A count of tokens, as people read it: `840`, `12,5 k`, `3,1 M`.
fn count(n: u64) -> String {
    // Allocated: a few characters, once per line.
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{} k", decimal(n as f64 / 1e3)),
        _ => format!("{} M", decimal(n as f64 / 1e6)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both languages say each text with the same placeholders.
    #[test]
    fn both_languages_carry_the_same_placeholders() {
        let holes = |s: &str| -> Vec<String> {
            s.split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect()
        };
        for (name, fr, en) in WORDS {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
