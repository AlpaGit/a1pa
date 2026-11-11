//! Dictation in words, in French and in English (AGENTS.md §9), the same in the window and
//! the terminal: the line under the composer, where a dictation is and what went wrong.

crate::texts! {
    /// The composer's microphone, the palette's entry.
    dictate { fr: "Dicter", en: "Dictate" }
    /// The line under the composer.
    dictation_listening {
        fr: "À l'écoute. Entrée écrit ce qui a été dit, Échap annule",
        en: "Listening. Enter writes what was said, Escape cancels",
    }
    dictation_writing { fr: "Transcription…", en: "Writing what was said…" }
    dictation_fetching {
        fr: "Téléchargement du modèle de dictée : {pct} %",
        en: "Downloading the dictation model: {pct}%",
    }
    dictation_heard_nothing { fr: "Rien n'a été entendu", en: "Nothing was heard" }
    dictation_no_mic {
        fr: "Aucun micro sur cet ordinateur",
        en: "No microphone on this computer",
    }
    dictation_mic_failed {
        fr: "Le micro ne s'est pas ouvert : {why}",
        en: "The microphone did not open: {why}",
    }
    dictation_model_failed {
        fr: "Le modèle de dictée n'a pas pu écrire : {why}",
        en: "The dictation model could not write: {why}",
    }
    dictation_unstarted {
        fr: "Le moteur de dictée n'a pas démarré : {why}",
        en: "The dictation engine did not start: {why}",
    }
    dictation_stopped {
        fr: "La transcription s'est arrêtée (mémoire pleine ou panne du moteur). Un modèle plus petit se choisit dans les réglages",
        en: "Transcription stopped (memory full or an engine failure). A smaller model can be chosen in the settings",
    }
    dictation_disk_failed {
        fr: "Le modèle de dictée ne s'est pas enregistré sur le disque : {why}",
        en: "The dictation model could not be saved to disk: {why}",
    }
    dictation_fetch_failed {
        fr: "Le modèle de dictée ne s'est pas téléchargé : {why}",
        en: "The dictation model did not download: {why}",
    }
    dictation_fetch_bad {
        fr: "Le fichier reçu n'était pas le modèle attendu : rien n'a été gardé",
        en: "The file received was not the expected model: nothing was kept",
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
