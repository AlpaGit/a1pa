//! What a palette opened empty offers first: a few actions the moment makes likely, before the
//! whole list (both interfaces). Nothing when the moment has nothing of its own: the list's
//! first entries are there anyway. The palette shows only on demand, so this adds no noise.

/// What the moment is, as the interface sees it in the conversation shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    /// At least one connector is set up.
    pub connectors: bool,
    /// A turn runs.
    pub running: bool,
    /// The turn waits for a usage limit to reset.
    pub limited: bool,
    /// That limit holds a ChatGPT account with banked resets (docs/CONNECTORS.md §3).
    pub resettable: bool,
    /// A coding agent's approval waits on the user.
    pub asking: bool,
    /// A question of the agent waits on the user's answer (`questions`).
    pub decisions: bool,
    /// The conversation works in folders.
    pub folders: bool,
    /// The conversation ran on another model lately.
    pub recent: bool,
    /// An instruction file of its folders is too large to load comfortably (`optimize`).
    pub big_instructions: bool,
    /// Its folders keep rules in one tool only that their shared file does not say yet
    /// (`tool_rules`).
    pub rules: bool,
    /// A plan a turn in Plan answered waits to run (`plus::plan`).
    pub plan: bool,
}

/// An action to offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suggestion {
    AddConnector,
    /// Spend one of the account's banked resets (its countdown first).
    UseReset,
    PickModel,
    Usage,
    Stop,
    AllowApproval,
    /// The agent's questions, the first one waiting focused.
    Decisions,
    Git,
    CommitMessage,
    PreviousModel,
    /// Optimize the instructions, too large (`optimize`).
    Optimize,
    /// Add to the shared file the rules a tool keeps alone (`tool_rules`).
    AddRules,
    /// Carry out the plan a turn in Plan answered.
    RunPlan,
}

/// How many are offered at most.
pub const MOST: usize = 4;

/// The actions to offer, the likeliest first.
pub fn suggest(m: &Moment) -> Vec<Suggestion> {
    use Suggestion::*;
    if !m.connectors {
        return vec![AddConnector];
    }
    let mut out: Vec<Suggestion> = Vec::new();
    // The plan waits on the user alone: first.
    if m.plan {
        out.push(RunPlan);
    }
    if m.asking {
        out.push(AllowApproval);
    }
    if m.decisions {
        out.push(Decisions);
    }
    if m.limited {
        if m.resettable {
            out.push(UseReset);
        }
        out.extend([PickModel, Usage]);
    } else if m.running {
        out.push(Stop);
    }
    if m.big_instructions {
        out.push(Optimize);
    }
    if m.rules {
        out.push(AddRules);
    }
    if m.folders {
        out.extend([Git, CommitMessage]);
    }
    if m.recent {
        out.push(PreviousModel);
    }
    out.truncate(MOST);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Suggestion::*;

    #[test]
    fn without_a_connector_adding_one_is_all() {
        assert_eq!(suggest(&Moment::default()), [AddConnector]);
    }

    #[test]
    fn the_moment_comes_first() {
        let base = Moment {
            connectors: true,
            ..Moment::default()
        };
        assert!(
            suggest(&base).is_empty(),
            "nothing of its own: the list as it is"
        );
        let limited = Moment {
            limited: true,
            running: true,
            ..base
        };
        assert_eq!(suggest(&limited)[..2], [PickModel, Usage]);
        let resettable = Moment {
            resettable: true,
            ..limited
        };
        assert_eq!(
            suggest(&resettable)[..3],
            [UseReset, PickModel, Usage],
            "a banked reset lifts the limit at once: offered first"
        );
        let working = Moment {
            running: true,
            folders: true,
            asking: true,
            recent: true,
            ..base
        };
        assert_eq!(
            suggest(&working),
            [AllowApproval, Stop, Git, CommitMessage],
            "four at most"
        );
        let asked = Moment {
            decisions: true,
            running: true,
            ..base
        };
        assert_eq!(
            suggest(&asked),
            [Decisions, Stop],
            "the agent's questions before stopping it"
        );
        let planned = Moment {
            connectors: true,
            folders: true,
            plan: true,
            ..Moment::default()
        };
        assert_eq!(
            suggest(&planned)[0],
            RunPlan,
            "the plan before the folders' Git"
        );
        let folders = Moment {
            folders: true,
            ..base
        };
        assert_eq!(suggest(&folders)[..2], [Git, CommitMessage]);
        let big = Moment {
            big_instructions: true,
            ..folders
        };
        assert_eq!(
            suggest(&big)[..3],
            [Optimize, Git, CommitMessage],
            "instructions too large to load: offered first of the folder's"
        );
    }
}
