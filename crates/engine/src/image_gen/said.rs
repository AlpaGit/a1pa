//! The "Image model" setting's words, the same in the window and the terminal (AGENTS.md §9).

crate::texts! {
    image_model { fr: "Modèle d'image", en: "Image model" }
    /// What the setting does, under its title.
    image_model_body {
        fr: "Qui fait les images qu'un agent demande, dans cet ordre, en sautant ceux qui sont à leur limite. Automatique : le connecteur de la conversation d'abord s'il en fait.",
        en: "Who makes the images an agent asks for, in this order, past those at their limit. Automatic: the conversation's own connector first when it makes them.",
    }
    /// Under the setting's title while one connector makes images (named beside it).
    image_model_only {
        fr: "Le seul de tes connecteurs qui fait les images qu'un agent demande.",
        en: "The one of your connectors that makes the images an agent asks for.",
    }
    image_model_auto { fr: "Automatique", en: "Automatic" }
    /// A palette's entry: connector `{name}` asked first.
    image_model_first { fr: "{name} d'abord", en: "{name} first" }
    /// The terminal palette's line: the setting set to `{value}`.
    image_model_entry { fr: "Modèle d'image : {value}", en: "Image model: {value}" }
}

#[cfg(test)]
mod tests {
    /// The setting's words carry the same holes in both languages.
    #[test]
    fn both_languages_say_every_text() {
        let holes = |s: &'static str| -> Vec<&'static str> {
            s.split('{')
                .skip(1)
                .filter_map(|r| r.split('}').next())
                .collect()
        };
        for (name, fr, en) in super::ALL {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
