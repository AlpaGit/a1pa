//! Going to a message's words, in French and in English (AGENTS.md §9), the same in every
//! interface; and how a row says a message (`row`) and when it was sent (`when`).

use std::borrow::Cow;

use super::Sent;

crate::texts! {
    /// The palette's entry, and the terminal's dialog, named.
    goto_action { fr: "Aller à un message", en: "Go to a message" }
    goto_filter { fr: "Chercher dans tes messages ici…", en: "Search your messages here…" }
    goto_reading { fr: "Lecture…", en: "Reading…" }
    goto_none {
        fr: "Rien encore : chaque message que tu envoies ici se retrouvera dans cette liste.",
        en: "Nothing yet: each message you send here will be found in this list.",
    }
    goto_nothing { fr: "Rien de trouvé.", en: "Nothing found." }
    /// The index catching up with the journals.
    goto_partial {
        fr: "La recherche se met à jour : d'autres messages viendront.",
        en: "The search is catching up: more messages will come.",
    }
    /// The list shows the latest: older ones are found by their words.
    goto_older {
        fr: "Les plus anciens se trouvent par leurs mots.",
        en: "Older ones are found by their words.",
    }
    /// Words typed: the newest that hold them show, older ones too may.
    goto_more {
        fr: "D'autres plus anciens les contiennent peut-être : précise tes mots.",
        en: "Older ones may hold them too: add words.",
    }
    /// The actions on the message highlighted: it is copied, it is edited (sending makes a
    /// branch).
    goto_copy { fr: "Copier le message", en: "Copy the message" }
    goto_edit { fr: "Modifier (crée une branche)", en: "Edit (makes a branch)" }
    goto_copied { fr: "Message copié", en: "Message copied" }
    /// A message without words of its own: the files it ends with, or its pictures.
    goto_files { fr: "Fichiers : {names}", en: "Files: {names}" }
    goto_image { fr: "Une image", en: "A picture" }
    goto_images { fr: "{n} images", en: "{n} pictures" }
    /// When a message was sent: under a minute, then how long ago.
    goto_just_now { fr: "à l'instant", en: "just now" }
    goto_ago { fr: "il y a {d}", en: "{d} ago" }
}

/// How a row says message `s`: its excerpt, else the files it ends with, else its pictures.
pub fn row(s: &Sent) -> Cow<'_, str> {
    if !s.snippet.is_empty() {
        return Cow::Borrowed(&s.snippet);
    }
    if !s.files.is_empty() {
        return Cow::Owned(goto_files().replace("{names}", &s.files.join(", ")));
    }
    match s.images {
        1 => Cow::Borrowed(goto_image()),
        n => Cow::Owned(goto_images().replace("{n}", &n.to_string())),
    }
}

/// When something happened at `date`, said at `now` (ms since the epoch), each interface
/// saying a duration its own way (`duration`).
pub fn when(now: i64, date: i64, duration: impl Fn(i64) -> String) -> String {
    match now - date {
        // Owned: one shape for both.
        ms if ms < 60_000 => goto_just_now().to_string(),
        ms => goto_ago().replace("{d}", &duration(ms)),
    }
}
