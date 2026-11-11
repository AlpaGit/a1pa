//! What an API key offers in the picker, from its provider's list and a1pa's catalog.

use alpaa_connectors::{EFFORTS, ListedModel, Model, OfferedModel, OfferedSpeed};

/// The models an API key offers in the picker, from what its provider lists (`listed`) and
/// a1pa's catalog of the key's kind (`catalog`): those both know, in the catalog's order (best
/// first), then every one only the provider knows, however old (the user hides one with a
/// gesture), the newest first (by the date it gives; those without one after, in its order).
/// Left out: what the provider says is on its way out, and a version of another model it lists
/// with a release date after its name, the same model pinned
/// (a catalog model listed only that way is offered under the catalog's id). The provider's word
/// comes first where it speaks; the catalog gives the rest: efforts, default effort and speeds.
pub(crate) fn offered(catalog: &[Model], listed: &[ListedModel]) -> Vec<OfferedModel> {
    // Borrowed: the live entries, walked for each model below.
    let live: Vec<&ListedModel> = listed.iter().filter(|m| !m.retiring).collect();
    let of_catalog_id = |id: &str| catalog.iter().any(|c| c.id == id || dated(id, c.id));
    // Owned: what the usage book keeps for the key, a handful of models.
    let mut out: Vec<OfferedModel> = Vec::with_capacity(live.len());
    for c in catalog {
        let entry = live
            .iter()
            .find(|m| m.id == c.id)
            .or_else(|| live.iter().find(|m| dated(&m.id, c.id)));
        if let Some(m) = entry {
            out.push(of_catalog(c, m));
        }
    }
    // Borrowed: the ones only the provider knows, newest first (a stable sort keeps its order
    // among those of one date, or of none).
    let mut unknown: Vec<&&ListedModel> = live
        .iter()
        .filter(|m| !of_catalog_id(&m.id) && !live.iter().any(|o| dated(&m.id, &o.id)))
        .collect();
    unknown.sort_by_key(|m| std::cmp::Reverse(m.created));
    out.extend(unknown.into_iter().map(|m| of_list(m)));
    out
}

/// Whether `id` is `base` with a release date after it (`gpt-6.1-sol-2026-10-01`,
/// `claude-x-20261001`): the same model, pinned.
fn dated(id: &str, base: &str) -> bool {
    let Some(date) = id.strip_prefix(base).and_then(|r| r.strip_prefix('-')) else {
        return false;
    };
    let digits = |s: &[u8]| s.iter().all(u8::is_ascii_digit);
    match date.as_bytes() {
        // `-20261001`, and OpenAI's older `-MMDD` (`gpt-4-0613`).
        d if d.len() == 8 || d.len() == 4 => digits(d),
        [y @ .., b'-', m1, m2, b'-', d1, d2] if y.len() == 4 => {
            digits(y) && digits(&[*m1, *m2, *d1, *d2])
        }
        _ => false,
    }
}

/// A model both know, under the catalog's id: the provider's name and efforts where it says
/// them (none, when it says it takes none), the catalog's efforts (every level), default effort
/// and speeds otherwise.
fn of_catalog(c: &Model, m: &ListedModel) -> OfferedModel {
    // Owned: the offer outlives the list (a few short words per model, once per read).
    OfferedModel {
        id: c.id.to_string(),
        model: c.id.to_string(),
        name: m.name.clone().unwrap_or_default(),
        about: String::new(),
        efforts: match &m.efforts {
            Some(said) => said.clone(),
            None => EFFORTS.iter().map(|e| e.to_string()).collect(),
        },
        default_effort: c.default_effort.map(str::to_string),
        speeds: c.speeds.iter().map(|s| OfferedSpeed::bare(s)).collect(),
    }
}

/// A model only its provider knows: what it says (its name, its efforts), no speed beyond the
/// normal one, its default effort the middle of its levels (`Offering::default_effort`).
fn of_list(m: &ListedModel) -> OfferedModel {
    // Owned: the offer outlives the list (a few short words per model, once per read).
    OfferedModel {
        id: m.id.clone(),
        model: m.id.clone(),
        name: m.name.clone().unwrap_or_default(),
        about: String::new(),
        efforts: m.efforts.clone().unwrap_or_default(),
        default_effort: None,
        speeds: Vec::new(),
    }
}
