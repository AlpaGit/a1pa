//! The models a connector's user added by hand and the names they gave models
//! (`[connector.own_models]`, docs/CONNECTORS.md §1.5), as one field of the settings writes
//! them: a model a line, `id` or `id = name`. An id the connector already offers is only named;
//! another one is added, after the connector's own.

use std::collections::BTreeMap;

use alpaa_connectors::OfferedModel;

use crate::config::{ConnectorConfig, OwnModels};

/// The field's text for `c`: the models added (named when they are), then the others named.
pub fn text(c: &ConnectorConfig) -> String {
    let Some(own) = &c.own_models else {
        return String::new();
    };
    let line = |id: &str| match own.names.get(id) {
        Some(name) => format!("{id} = {name}"),
        None => id.to_string(),
    };
    // One line per model, joined once into the field's text.
    let lines: Vec<String> = own
        .added
        .iter()
        .map(|id| line(id))
        .chain(
            own.names
                .keys()
                .filter(|id| !own.added.contains(id))
                .map(|id| line(id)),
        )
        .collect();
    lines.join("\n")
}

/// What `c` offers on its own, the user's additions aside: its catalog or its settings' list,
/// or what its account `told` (the ids a model goes by once its CLI is read). Owned: a copy of
/// the connector without them, borrowed from for a few dozen ids, once per save.
pub fn offered(c: &ConnectorConfig, told: &[OfferedModel]) -> Vec<String> {
    let mut bare = c.clone();
    bare.own_models = None;
    let o = crate::connect::Offering {
        config: &bare,
        offered: told,
    };
    o.models().into_iter().map(str::to_string).collect()
}

/// What the field's `text` sets, beside the models the connector `offered` (`offered`); None:
/// nothing (no model added, none named). A line with a name and no id is skipped, as is a name
/// left empty.
pub fn read(offered: &[String], text: &str) -> Option<OwnModels> {
    let mut own = OwnModels {
        added: Vec::new(),
        names: BTreeMap::new(),
    };
    for line in text.lines() {
        let (id, name) = match line.split_once('=') {
            Some((id, name)) => (id.trim(), name.trim()),
            None => (line.trim(), ""),
        };
        if id.is_empty() {
            continue;
        }
        if !offered.iter().any(|o| o == id) && !own.added.iter().any(|a| a == id) {
            // Owned: the settings keep the ids typed.
            own.added.push(id.to_string());
        }
        if !name.is_empty() {
            // Owned: the settings keep the name typed.
            own.names.insert(id.to_string(), name.to_string());
        }
    }
    (!own.is_default()).then_some(own)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConnectorKind;

    #[test]
    fn a_line_adds_a_model_or_names_one() {
        let mut c = crate::connect::tests::of(ConnectorKind::ChatgptAccount);
        let builtin = crate::connect::models(&c)[0].to_string();
        let typed = format!("my-model = Mine\n\n{builtin} = Big\n= nameless\nother\nmy-model");
        let own = read(&offered(&c, &[]), &typed).expect("models set");
        assert_eq!(
            own.added,
            ["my-model", "other"],
            "the built-in one is only named"
        );
        assert_eq!(own.names["my-model"], "Mine");
        assert_eq!(own.names[&builtin], "Big");
        c.own_models = Some(own);
        let models = crate::connect::models(&c);
        assert!(
            models.ends_with(&["my-model", "other"]),
            "added after the connector's own"
        );
        assert_eq!(
            text(&c),
            format!("my-model = Mine\nother\n{builtin} = Big"),
            "the field shows what it set"
        );
        let label = crate::connect::Offering::settings(&c).label(&builtin, "Demo");
        assert_eq!(label, "Big", "the user's name wins");
        assert_eq!(read(&[], " \n"), None, "nothing typed sets nothing");
    }
}
