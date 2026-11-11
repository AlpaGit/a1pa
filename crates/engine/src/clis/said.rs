//! What a connector's CLI needs, in a sentence, in French and in English (AGENTS.md §9): the
//! same in the window and the terminal (the settings' card, a failed turn's card).

use super::{CliState, CliView};

crate::texts! {
    cli_broken {
        fr: "{cli} {version} ne marche pas avec a1pa : mets-le à jour.",
        en: "{cli} {version} does not work with a1pa: update it.",
    }
    cli_broken_by_hand {
        fr: "{cli} {version} ne marche pas avec a1pa : mets-le à jour comme tu l'as installé.",
        en: "{cli} {version} does not work with a1pa: update it the way you installed it.",
    }
    cli_update_failed {
        fr: "La mise à jour de {cli} n'a pas abouti : {why}",
        en: "The update of {cli} did not go through: {why}",
    }
}

/// The sentence of a connector's CLI (a view exists only for a version a1pa cannot work with,
/// an update under way, or one that failed). Built for the line that shows it.
pub fn said(cli: &CliView) -> String {
    match &cli.state {
        CliState::Failed(why) => cli_update_failed()
            .replace("{cli}", &cli.name)
            .replace("{why}", &crate::words::plain(why)),
        _ if cli.update.is_some() => cli_broken()
            .replace("{cli}", &cli.name)
            .replace("{version}", &cli.version),
        _ => cli_broken_by_hand()
            .replace("{cli}", &cli.name)
            .replace("{version}", &cli.version),
    }
}

#[cfg(test)]
mod tests {
    /// Each text exists in both languages, with the same placeholders.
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
