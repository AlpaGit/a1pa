use super::*;

/// Closing hides only while something keeps a1pa, a second launch can reach it, and the user
/// did not ask to quit; hidden, the watcher says what changed, quits once nothing keeps a1pa,
/// and ends when the window comes back or a newer hiding took over.
#[test]
fn closing_hides_while_work_goes_on_and_quits_once_it_ends() {
    let work = Background {
        working: 1,
        ..Default::default()
    };
    assert_eq!(
        hides(false, true, true),
        cfg!(any(windows, target_os = "linux", target_os = "macos")),
        "with work"
    );
    assert!(!hides(false, false, true), "without work: closing quits");
    assert!(!hides(true, true, true), "quitting for real");
    assert!(
        !hides(false, true, false),
        "a second launch could not reach it"
    );

    let wake = Background {
        wakes: 1,
        ..Default::default()
    };
    assert_eq!(
        step(
            true,
            true,
            false,
            || work,
            work,
            Duration::ZERO,
            Duration::ZERO
        ),
        Step::Nothing
    );
    assert_eq!(
        step(
            true,
            true,
            false,
            || wake,
            work,
            Duration::ZERO,
            Duration::ZERO
        ),
        Step::Say(wake)
    );
    assert_eq!(
        step(
            true,
            true,
            false,
            Background::default,
            wake,
            Duration::ZERO,
            Duration::ZERO
        ),
        Step::Quit,
        "nothing left: quits"
    );
    let never = || -> Background { unreachable!("not looked at") };
    assert_eq!(
        step(
            false,
            true,
            false,
            never,
            work,
            Duration::ZERO,
            Duration::ZERO
        ),
        Step::Stop,
        "reopened"
    );
    assert_eq!(
        step(
            true,
            false,
            false,
            never,
            work,
            Duration::ZERO,
            Duration::ZERO
        ),
        Step::Stop,
        "a newer one"
    );
    assert_eq!(
        step(
            true,
            true,
            true,
            never,
            work,
            Duration::ZERO,
            Duration::ZERO
        ),
        Step::Stop,
        "coming back: never quits under the user"
    );
    // The command line's host: nothing keeps it, but it stays its minute, saying so.
    let minute = Duration::from_secs(60);
    let idle = Background::default();
    let quiet = Duration::from_secs(30);
    assert_eq!(
        step(true, true, false, Background::default, work, quiet, minute),
        Step::Say(idle)
    );
    assert_eq!(
        step(true, true, false, Background::default, idle, quiet, minute),
        Step::Nothing
    );
    assert_eq!(
        step(true, true, false, Background::default, idle, minute, minute),
        Step::Quit
    );
}
