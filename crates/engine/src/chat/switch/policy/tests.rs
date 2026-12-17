use super::*;

const H: i64 = 3_600_000;
const NOW: i64 = 100 * H;

/// An account told just now: its five hours `short` used, resetting in 3 hours, and its week
/// `week` used, resetting at `week_resets`.
fn acc(short: f32, week: f32, week_resets: i64) -> Candidate {
    Candidate {
        usable: true,
        reachable: true,
        in_rotation: true,
        paid: false,
        let_in: false,
        windows: vec![
            Seen {
                span: Span::Short,
                used: short,
                resets_at: Some(NOW + 3 * H),
            },
            Seen {
                span: Span::Week,
                used: week,
                resets_at: Some(week_resets),
            },
        ],
        over_spend: false,
        line: None,
        fresh: true,
    }
}

fn key(let_in: bool) -> Candidate {
    Candidate {
        paid: true,
        let_in,
        windows: Vec::new(),
        ..acc(0.0, 0.0, NOW)
    }
}

fn ask(strategy: Strategy, order: &[Candidate]) -> Ask<'_> {
    Ask {
        strategy,
        lines: Lines {
            short: LINE,
            week: None,
        },
        order,
        current: 0,
        by_hand: false,
        home: None,
        last_move: None,
        bar: None,
        now: NOW,
        return_to_preferred: true,
    }
}

fn to(c: Choice) -> Option<usize> {
    match c {
        Choice::Move(k, _) => Some(k),
        _ => None,
    }
}

/// Room on the five hours' ruler: at its line a window has what the five hours have at theirs,
/// whatever its line; with one line for all, simply what is left.
#[test]
fn room_is_measured_on_the_five_hours_ruler() {
    assert!((line_room(0.4, 0.9, 0.9) - 0.6).abs() < 1e-6);
    assert!((line_room(0.97, 0.97, 0.9) - 0.1).abs() < 1e-6);
    assert!((line_room(0.0, 0.97, 0.9) - 1.0).abs() < 1e-6);
    assert!(line_room(1.0, 0.97, 0.9).abs() < 1e-6);
    // 93 % of a week under a 97 line has more room than 95 % of five hours under 90.
    assert!(line_room(0.93, 0.97, 0.9) > line_room(0.95, 0.9, 0.9));
}

/// The most room, by default on one line of 90 % for every window: it stays under, leaves at a
/// line for the roomiest; with a week line of its own, the week is judged against it.
#[test]
fn most_room_leaves_at_a_line_for_the_roomiest() {
    let order = [
        acc(0.5, 0.92, NOW + 200 * H),
        acc(0.2, 0.5, NOW + 300 * H),
        acc(0.1, 0.2, NOW + 400 * H),
    ];
    let a = ask(Strategy::MostRoom, &order);
    match choose(&a) {
        Choice::Move(2, Why::Over(b)) => {
            assert_eq!(b.seen.span, Span::Week, "the week holds it back");
            assert!((b.line - 0.9).abs() < 1e-6, "one line for every window");
        }
        other => panic!("{other:?}"),
    }
    let mut a = ask(Strategy::MostRoom, &order);
    a.lines.week = Some(0.97);
    assert_eq!(choose(&a), Choice::Stay, "92 % of a week is under 97 %");
}

/// A move under the lines needs ten points more room: two accounts near the line never trade.
#[test]
fn the_margin_is_ten_points_of_room() {
    // 91 % against 82 %: 9 points more room, no move; against 80 %: 11, a move.
    let order = [acc(0.91, 0.2, NOW + 200 * H), acc(0.82, 0.2, NOW + 300 * H)];
    assert_eq!(choose(&ask(Strategy::MostRoom, &order)), Choice::Stay);
    let order = [acc(0.91, 0.2, NOW + 200 * H), acc(0.80, 0.2, NOW + 300 * H)];
    assert_eq!(to(choose(&ask(Strategy::MostRoom, &order))), Some(1));
    // Exactly ten points (95 % against 85 %): a move, whatever the shares round to.
    let order = [acc(0.95, 0.2, NOW + 200 * H), acc(0.85, 0.2, NOW + 300 * H)];
    assert_eq!(to(choose(&ask(Strategy::MostRoom, &order))), Some(1));
}

/// Never onto an account over its lines while one is under them; with all over theirs, the most
/// room left before a limit, only twice ours or three points more, the smaller of the two, the
/// sooner reset breaking a tie.
#[test]
fn with_all_over_only_clearly_more_room_moves() {
    let order = [acc(0.96, 0.5, NOW + 200 * H), acc(0.94, 0.5, NOW + 300 * H)];
    // 4 % left against 6 %: less than 4 + 3 and less than twice.
    assert_eq!(choose(&ask(Strategy::MostRoom, &order)), Choice::Stay);
    let order = [acc(0.98, 0.5, NOW + 200 * H), acc(0.95, 0.5, NOW + 300 * H)];
    // 2 % left against 5 %: more than twice.
    assert_eq!(to(choose(&ask(Strategy::MostRoom, &order))), Some(1));
    // 5 % left against 8 %: exactly three points more.
    let order = [acc(0.95, 0.5, NOW + 200 * H), acc(0.92, 0.5, NOW + 300 * H)];
    assert_eq!(to(choose(&ask(Strategy::MostRoom, &order))), Some(1));
    // A tie: the one that resets first.
    let mut soon = acc(0.93, 0.5, NOW + 300 * H);
    soon.windows[0].resets_at = Some(NOW + H);
    let order = [
        acc(0.99, 0.5, NOW + 200 * H),
        acc(0.93, 0.5, NOW + 300 * H),
        soon,
    ];
    assert_eq!(to(choose(&ask(Strategy::MostRoom, &order))), Some(2));
}

/// A window at 100 %, or an account that can't answer: it leaves at once, past the delay, the
/// margin and a pick made by hand, to any account with room, over its lines or not.
#[test]
fn at_its_limit_it_escapes_at_once() {
    let order = [acc(1.0, 0.5, NOW + 200 * H), acc(0.95, 0.5, NOW + 300 * H)];
    let mut a = ask(Strategy::MostRoom, &order);
    a.last_move = Some(NOW - 60_000);
    a.by_hand = true;
    assert!(matches!(choose(&a), Choice::Move(1, Why::Over(b)) if b.seen.used >= 1.0));
    let mut down = [acc(0.1, 0.1, NOW + 200 * H), acc(0.95, 0.5, NOW + 300 * H)];
    down[0].usable = false;
    let mut a = ask(Strategy::MostRoom, &down);
    a.last_move = Some(NOW - 60_000);
    assert_eq!(choose(&a), Choice::Move(1, Why::Unusable));
}

/// A move over a line waits five minutes after the last one.
#[test]
fn a_delay_holds_a_move_over_a_line() {
    let order = [acc(0.95, 0.5, NOW + 200 * H), acc(0.1, 0.1, NOW + 300 * H)];
    let mut a = ask(Strategy::MostRoom, &order);
    a.last_move = Some(NOW - 60_000);
    assert_eq!(choose(&a), Choice::Stay);
    a.last_move = Some(NOW - DELAY_MS);
    assert_eq!(to(choose(&a)), Some(1));
}

/// An account whose windows say nothing is never a target, even for an escape; out of
/// rotation, never either. A key: only one the user let in, and only as the last resort.
#[test]
fn unknown_accounts_never_and_keys_last() {
    let mut unknown = acc(0.0, 0.0, NOW);
    unknown.windows.clear();
    let mut out = acc(0.1, 0.1, NOW + 300 * H);
    out.in_rotation = false;
    let order = [
        acc(0.95, 0.5, NOW + 200 * H),
        unknown,
        out,
        key(false),
        key(true),
        acc(0.5, 0.5, NOW + 400 * H),
    ];
    assert_eq!(to(choose(&ask(Strategy::MostRoom, &order))), Some(5));
    // Nothing better: the key let in, for every strategy, the user's order too.
    let order = [
        acc(0.95, 0.5, NOW + 200 * H),
        acc(0.97, 0.5, NOW + 300 * H),
        key(false),
        key(true),
    ];
    for s in [
        Strategy::MostRoom,
        Strategy::WeekFirst,
        Strategy::ExpiresFirst,
        Strategy::MyOrder,
    ] {
        assert_eq!(to(choose(&ask(s, &order))), Some(3), "{s:?}");
    }
    // Under its lines, never a key.
    let order = [acc(0.5, 0.5, NOW + 200 * H), key(true)];
    assert_eq!(choose(&ask(Strategy::ExpiresFirst, &order)), Choice::Stay);
}

/// Off a key, the last resort: back to an account as soon as one is under its lines.
#[test]
fn off_a_key_as_soon_as_an_account_is_ready() {
    let order = [key(true), acc(0.95, 0.5, NOW + 200 * H), acc(0.5, 0.5, NOW)];
    let mut a = ask(Strategy::MostRoom, &order);
    assert_eq!(choose(&a), Choice::Move(2, Why::Account));
    a.by_hand = true;
    assert_eq!(choose(&a), Choice::Stay, "a key picked by hand stays");
}

/// An account's own line stands for the five hours': for every window while the week follows
/// it, for the five hours alone once the week has a line.
#[test]
fn an_accounts_own_line_is_its_five_hours() {
    let mut order = [acc(0.5, 0.85, NOW + 200 * H), acc(0.1, 0.1, NOW + 300 * H)];
    order[0].line = Some(0.8);
    assert_eq!(to(choose(&ask(Strategy::MostRoom, &order))), Some(1));
    let mut a = ask(Strategy::MostRoom, &order);
    a.lines.week = Some(0.97);
    assert_eq!(choose(&a), Choice::Stay, "85 % of a week under 97 %");
    order[0].windows[0].used = 0.82;
    let a = Ask {
        lines: Lines {
            short: LINE,
            week: Some(0.97),
        },
        ..ask(Strategy::MostRoom, &order)
    };
    assert_eq!(to(choose(&a)), Some(1), "82 % of five hours over its 80");
}

/// The switch never undoes its last move unless the account it left recovered: more room than
/// when it left, an earlier reset, or clearly more than ours now.
#[test]
fn the_last_move_is_not_undone_unless_the_account_left_recovered() {
    // It left 0 at 94 % (6 % left); now on 1 at 93 %, over its line: 0 still at 94 %.
    let order = [acc(0.94, 0.3, NOW + 200 * H), acc(0.93, 0.3, NOW + 300 * H)];
    let left = Left {
        raw: Some(0.06),
        recovers_at: Some(NOW + 3 * H),
    };
    let mut a = ask(Strategy::MostRoom, &order);
    a.current = 1;
    a.bar = Some(Bar {
        from: 0,
        left: Some(left),
    });
    assert_eq!(choose(&a), Choice::Stay);
    // The window it left reset: 20 % used, 80 % left, far more than then.
    let order = [acc(0.2, 0.3, NOW + 200 * H), acc(0.93, 0.3, NOW + 300 * H)];
    let a = Ask { order: &order, ..a };
    assert_eq!(to(choose(&a)), Some(0));
    // Nothing kept of when it left (a restart): no evidence, the bar is light.
    let order = [acc(0.94, 0.3, NOW + 200 * H), acc(0.98, 0.3, NOW + 300 * H)];
    let a = Ask {
        order: &order,
        bar: Some(Bar {
            from: 0,
            left: None,
        }),
        ..a
    };
    assert_eq!(to(choose(&a)), Some(0), "6 % against 2 %: clearly more");
}

/// What expires first: toward the account whose week resets strictly sooner, even under the
/// line, ranked by that reset; nothing when ours is unknown; on windows told just now, else it
/// reads them first; never over a pick made by hand.
#[test]
fn what_expires_first_goes_before_the_line() {
    let order = [
        acc(0.1, 0.3, NOW + 150 * H),
        acc(0.1, 0.3, NOW + 120 * H),
        acc(0.1, 0.3, NOW + 110 * H),
    ];
    assert_eq!(
        choose(&ask(Strategy::ExpiresFirst, &order)),
        Choice::Move(2, Why::Expires)
    );
    let mut stale = order.clone();
    stale[2].fresh = false;
    assert_eq!(
        choose(&ask(Strategy::ExpiresFirst, &stale)),
        Choice::Read([0, 2])
    );
    let mut unknown = order.clone();
    unknown[0].windows[1].resets_at = None;
    assert_eq!(choose(&ask(Strategy::ExpiresFirst, &unknown)), Choice::Stay);
    let mut a = ask(Strategy::ExpiresFirst, &order);
    a.by_hand = true;
    assert_eq!(choose(&a), Choice::Stay);
}

/// Week first: it leaves at the line as the most room does, toward the week that ends first
/// among those it may land on.
#[test]
fn week_first_lands_on_the_week_that_ends_first() {
    let order = [
        acc(0.95, 0.3, NOW + 150 * H),
        acc(0.1, 0.3, NOW + 140 * H),
        acc(0.5, 0.3, NOW + 110 * H),
    ];
    assert_eq!(to(choose(&ask(Strategy::WeekFirst, &order))), Some(2));
    assert_eq!(to(choose(&ask(Strategy::MostRoom, &order))), Some(1));
    let calm = [acc(0.5, 0.3, NOW + 150 * H), acc(0.1, 0.3, NOW + 110 * H)];
    assert_eq!(choose(&ask(Strategy::WeekFirst, &calm)), Choice::Stay);
}

/// The user's order: the first account ready (under its lines), with no margin; back to an
/// earlier one once it is; never onto one over a line, but a turn that can't run where it is
/// takes the most room left rather than wait.
#[test]
fn my_order_takes_the_first_ready_account() {
    let order = [
        acc(0.95, 0.5, NOW + 200 * H),
        acc(0.92, 0.1, NOW + 300 * H),
        acc(0.89, 0.1, NOW + 400 * H),
    ];
    assert_eq!(to(choose(&ask(Strategy::MyOrder, &order))), Some(2));
    let order = [acc(0.85, 0.1, NOW + 200 * H), acc(0.1, 0.1, NOW + 300 * H)];
    let mut a = ask(Strategy::MyOrder, &order);
    a.current = 1;
    assert_eq!(choose(&a), Choice::Move(0, Why::Preferred));
    a.return_to_preferred = false;
    assert_eq!(choose(&a), Choice::Stay);
    let over = [acc(0.95, 0.5, NOW + 200 * H), acc(0.92, 0.1, NOW + 300 * H)];
    assert_eq!(choose(&ask(Strategy::MyOrder, &over)), Choice::Stay);
    let mut down = over.clone();
    down[0].usable = false;
    assert_eq!(to(choose(&ask(Strategy::MyOrder, &down))), Some(1));
}

/// The project's account: the switch leaves for it first (a key there is the user's choice),
/// comes back to it once it is under its lines, and keeps the turn there; never over a pick made
/// by hand nor out of rotation.
#[test]
fn the_projects_account_comes_first_and_back() {
    let order = [
        acc(0.95, 0.5, NOW + 200 * H),
        acc(0.1, 0.1, NOW + 300 * H),
        key(false),
    ];
    let mut a = ask(Strategy::MostRoom, &order);
    a.home = Some(2);
    assert!(matches!(choose(&a), Choice::Move(2, Why::Over(_))));
    let calm = [acc(0.1, 0.1, NOW + 200 * H), acc(0.3, 0.3, NOW + 300 * H)];
    let mut a = ask(Strategy::MostRoom, &calm);
    a.home = Some(1);
    assert_eq!(choose(&a), Choice::Move(1, Why::Home));
    a.by_hand = true;
    assert_eq!(choose(&a), Choice::Stay);
    let mut out = calm.clone();
    out[1].in_rotation = false;
    let mut a = ask(Strategy::MostRoom, &out);
    a.home = Some(1);
    assert_eq!(choose(&a), Choice::Stay, "out of rotation");
    let mut a = ask(Strategy::MostRoom, &calm);
    a.current = 1;
    a.home = Some(1);
    for strategy in [Strategy::MyOrder, Strategy::ExpiresFirst] {
        a.strategy = strategy;
        assert_eq!(choose(&a), Choice::Stay, "{strategy:?}");
    }
    let mut unread = calm.clone();
    unread[1].windows.clear();
    let mut a = ask(Strategy::MostRoom, &unread);
    a.home = Some(1);
    assert_eq!(
        choose(&a),
        Choice::Stay,
        "back only once its windows say so"
    );
}

/// A key past its day's amount leaves for that reason.
#[test]
fn a_key_over_its_day_says_so() {
    let mut k = key(true);
    k.over_spend = true;
    let order = [k, acc(0.1, 0.1, NOW + 300 * H)];
    assert_eq!(
        choose(&ask(Strategy::MostRoom, &order)),
        Choice::Move(1, Why::Spend)
    );
}

/// Where a conversation another one starts begins among `all`, one line for every window.
fn starts(all: &[Candidate], named: usize, home: Option<usize>, first: First) -> usize {
    let lines = Lines {
        short: LINE,
        week: None,
    };
    start(all, named, home, first, lines, NOW)
}

#[test]
fn the_first_turn_uses_the_switch_policy_in_effect_after_launch() {
    let order = [
        acc(0.1, 0.1, NOW + 150 * H),
        acc(0.2, 0.4, NOW + 20 * H),
        acc(1.0, 0.4, NOW + 5 * H),
    ];
    let launched = starts(&order, 2, None, First::WeekEnds);
    assert_eq!(launched, 1);
    let mut turn = ask(Strategy::MyOrder, &order);
    turn.current = launched;
    assert_eq!(choose(&turn), Choice::Move(0, Why::Preferred));
    turn.return_to_preferred = false;
    assert_eq!(choose(&turn), Choice::Stay);
}

/// A conversation another one starts begins on the ready account whose week ends first,
/// whichever was named: past one over a line, one out of usage and one kept out of rotation,
/// though their weeks end sooner. The project's account, ready, comes before any; with the same
/// week, the one named stays.
#[test]
fn a_started_conversation_takes_the_ready_account_whose_week_ends_first() {
    let over = acc(0.95, 0.5, NOW + 5 * H);
    let spent = acc(1.0, 0.2, NOW + 2 * H);
    let kept = Candidate {
        in_rotation: false,
        ..acc(0.0, 0.0, NOW + H)
    };
    let accounts = [
        acc(0.1, 0.1, NOW + 100 * H),
        acc(0.5, 0.5, NOW + 20 * H),
        over,
        spent,
        kept,
    ];
    let by_week = First::WeekEnds;
    // The week of the one kept out of rotation ends first of all, with nothing used.
    assert_eq!(starts(&accounts, 0, None, by_week), 1, "none kept out");
    assert_eq!(starts(&accounts, 2, None, by_week), 1);
    // The week of the project's account is the last to end.
    assert_eq!(starts(&accounts, 1, Some(0), by_week), 0, "home");
    assert_eq!(starts(&accounts, 1, Some(2), by_week), 1, "home over");
    let even = [acc(0.1, 0.1, NOW + 20 * H), acc(0.1, 0.1, NOW + 20 * H)];
    assert_eq!(starts(&even, 1, None, by_week), 1, "a tie");
}

/// Under the user's own order, it begins on the first account of the list that is ready, though
/// the week of a later one ends sooner; the project's account still comes before any; with none
/// ready, the order says nothing: the most room, as without it.
#[test]
fn under_the_users_order_a_started_conversation_takes_its_first_ready_account() {
    let accounts = [
        acc(0.95, 0.5, NOW + 5 * H),
        acc(0.1, 0.1, NOW + 100 * H),
        acc(0.5, 0.5, NOW + 20 * H),
    ];
    assert_eq!(starts(&accounts, 2, None, First::Listed), 1);
    assert_eq!(
        starts(&accounts, 0, None, First::Listed),
        1,
        "past one over"
    );
    assert_eq!(starts(&accounts, 1, Some(2), First::Listed), 2, "home");
    let over = [acc(0.97, 0.5, NOW + 9 * H), acc(0.92, 0.5, NOW + 50 * H)];
    assert_eq!(starts(&over, 0, None, First::Listed), 1, "the most room");
}

/// With no account ready, the one with the most left before a limit; failing that, one whose
/// windows say nothing rather than one at its limit; all at their limit, the one back first.
#[test]
fn with_no_account_ready_a_started_conversation_goes_where_it_waits_least() {
    let over = [acc(0.97, 0.5, NOW + 9 * H), acc(0.92, 0.5, NOW + 50 * H)];
    let by_week = First::WeekEnds;
    assert_eq!(starts(&over, 0, None, by_week), 1, "the most room");
    let limited = |short: f32, week: f32, week_resets: i64| Candidate {
        usable: false,
        ..acc(short, week, week_resets)
    };
    let untold = Candidate {
        windows: Vec::new(),
        ..acc(0.0, 0.0, NOW)
    };
    // The five hours of the first end in 3 hours, the week of the second in 2.
    let spent = [
        limited(1.0, 0.3, NOW + 90 * H),
        limited(0.2, 1.0, NOW + 2 * H),
        untold,
    ];
    assert_eq!(starts(&spent, 0, None, by_week), 2, "nothing told");
    assert_eq!(starts(&spent[..2], 0, None, by_week), 1, "back first");
    let out = Candidate {
        reachable: false,
        usable: false,
        ..acc(0.0, 0.0, NOW + H)
    };
    assert_eq!(starts(&[spent[0].clone(), out], 0, None, by_week), 0);
}
