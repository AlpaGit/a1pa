use super::*;
use crate::skills::{Mode, parse};

fn judged(name: &str, state: State) -> Judged {
    let text =
        format!("---\nname: {name}\ndescription: Use for {name} work.\n---\n\nDo {name} well.\n");
    Judged {
        skill: parse(&text, None).unwrap(),
        mode: Mode::Auto,
        state,
        reason: None,
    }
}

/// The present skills whole, the offered ones by name and description with the tool to load
/// them, nothing of an absent one; an agent that lists the offered ones itself gets the present
/// ones and is told to load a matching listed one; a model with no tool gets the present ones
/// and nothing of the others; nothing at all says nothing.
#[test]
fn a_turn_reads_its_skills_before_the_view() {
    let all = [
        judged("rust", State::Present),
        judged("testing", State::Offered),
        judged("gone", State::Absent),
    ];
    let b = block(&all, Reach::Tool, true).unwrap();
    assert!(
        b.contains(
            "<skill name=\"rust\">
Do rust well.
</skill>"
        ),
        "{b}"
    );
    assert!(b.contains("- testing: Use for testing work."), "{b}");
    assert!(b.contains("skill tool"));
    assert!(!b.contains("gone") && !b.contains("name: rust"), "{b}");
    let listed = block(&all, Reach::Agent, true).unwrap();
    assert!(listed.contains("Do rust well.") && !listed.contains("testing"));
    assert!(listed.contains("load it first"), "{listed}");
    // Only offered ones, listed by the agent: the block points to them, and names none.
    let pointing = block(&all[1..], Reach::Agent, true).unwrap();
    assert!(pointing.contains("load it first") && !pointing.contains("testing"));
    let bare = block(&all, Reach::Nothing, true).unwrap();
    assert!(
        bare.contains("Do rust well.") && !bare.contains("skill tool"),
        "{bare}"
    );
    assert!(!bare.contains("testing"), "no way to load it: not named");
    assert_eq!(block(&all[1..], Reach::Nothing, true), None);
    assert_eq!(block(&all[2..], Reach::Agent, true), None);
    assert_eq!(block(&all[2..], Reach::Tool, true), None);
}

/// For a model whose context cannot hold them beside its view, the present skills are named as
/// the offered ones, where a way to load them reaches it, and left out where none does.
#[test]
fn a_small_context_names_the_present_skills() {
    let all = [
        judged("rust", State::Present),
        judged("testing", State::Offered),
    ];
    let named = block(&all, Reach::Tool, false).unwrap();
    assert!(
        !named.contains("<skill") && !named.contains("given whole"),
        "{named}"
    );
    assert!(named.contains("- testing: ") && named.contains("- rust: Use for rust work."));
    assert!(
        named.contains(
            "Applying here:
- rust: Use for rust work."
        ),
        "{named}"
    );
    let pointing = block(&all[..1], Reach::Agent, false).unwrap();
    assert!(
        pointing.contains("apply here: load rust before you answer"),
        "{pointing}"
    );
    assert!(
        !pointing.contains("more skills"),
        "nothing given whole: no more"
    );
    assert_eq!(block(&all, Reach::Nothing, false), None);
}

/// The tool gives a skill's body by its name, whatever its case; an unknown or absent name says
/// which names there are.
#[test]
fn the_tool_loads_a_skill_by_its_name() {
    let all = [
        judged("rust", State::Present),
        judged("testing", State::Offered),
        judged("gone", State::Absent),
    ];
    let got = load(&all, &json!({ "name": "Testing" }));
    assert_eq!(got, "<skill name=\"testing\">\nDo testing well.\n</skill>");
    // A header that ends the file, BOM and Windows line ends: the body only, or nothing.
    assert_eq!(body("\u{feff}---\r\nname: x\r\n---\r\nBody.\r\n"), "Body.");
    assert_eq!(body("---\nname: x\n---"), "");
    assert_eq!(body("No header."), "No header.");
    let got = load(&all, &json!({ "name": "gone" }));
    assert!(
        got.contains("rust, testing") && !got.contains("gone."),
        "{got}"
    );
}
