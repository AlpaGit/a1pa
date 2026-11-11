//! The pairing in words, in French and in English (AGENTS.md §9), the same in the window's page
//! and the terminal's dialog: the code to scan, a phone that asks to connect, one let in.

crate::texts! {
    connect_phone { fr: "Connecter un téléphone", en: "Connect a phone" }
    /// A phone spent the code: the user lets it in, or not.
    phone_asking_title { fr: "Un téléphone veut se connecter", en: "A phone wants to connect" }
    phone_asking_unnamed { fr: "Un téléphone sans nom", en: "A phone with no name" }
    phone_accept { fr: "Accepter", en: "Accept" }
    phone_refuse { fr: "Refuser", en: "Refuse" }
    phone_scan {
        fr: "Scanne ce code avec l'appareil photo du téléphone : a1pa s'ouvre dans son navigateur, et le téléphone s'en souviendra.",
        en: "Scan this code with the phone's camera: a1pa opens in its browser, and the phone will remember.",
    }
    phone_preparing { fr: "Préparation du code…", en: "Preparing the code…" }
    /// The local route listens, but no address of the PC on a network was found.
    phone_no_network {
        fr: "Aucun réseau trouvé sur ce PC : relie-le au même réseau que le téléphone.",
        en: "No network found on this PC: connect it to the same network as the phone.",
    }
    phone_paired { fr: "Téléphone connecté. Tu peux fermer cette page.", en: "Phone connected. You can close this page." }
    /// The terminal: a code taller or wider than the terminal, which can't be cut.
    phone_too_small {
        fr: "Agrandis le terminal pour voir le code ({w} colonnes, {h} lignes).",
        en: "Make the terminal larger to see the code ({w} columns, {h} rows).",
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
