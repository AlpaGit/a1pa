//! What the copy buttons copy: a message's Markdown source, exactly as it was written (links,
//! formatting and the pages of a long message joined), never its rendered text.

use std::collections::BTreeMap;

use alpaa_core::Kind;
use alpaa_engine::Root;

use crate::model::{Item, items};

fn root(i: u64, kind: Kind, text: &str, more: bool) -> (u64, Root) {
    (
        i,
        Root {
            i,
            kind,
            text: text.into(),
            date: 0,
            images: vec![],
            imported: false,
            line: None,
            more,
        },
    )
}

/// A reply logged in two pages, with a link and formatting: the copy button gets its Markdown
/// whole, byte for byte, as the user's own message.
#[test]
fn a_reply_copies_as_its_exact_markdown() {
    let first =
        "Voir [la doc](https://example.com/a_b?x=1) et **ceci** :\n\n```rust\nfn main() {}\n";
    let second = "```\n\n- un\n- deux\n";
    let roots: BTreeMap<u64, Root> = [
        root(0, Kind::User, "Une *question* ?", false),
        root(1, Kind::Agent, first, true),
        root(2, Kind::Agent, second, false),
    ]
    .into_iter()
    .collect();
    let shown = items(&roots);
    assert_eq!(
        shown,
        vec![
            Item::User {
                first: 0,
                text: "Une *question* ?".into(),
                images: std::sync::Arc::new([]),
                files: None,
            },
            Item::Agent {
                first: 1,
                text: format!("{first}{second}").into()
            },
        ]
    );
}
