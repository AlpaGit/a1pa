//! The branch picker, scoped to one conversation's family. Order is set when it opens; turning
//! a row's live status over must never move that row under the user's pointer or keyboard.

use std::collections::HashMap;

use alpaa_engine::conversations::Meta;
use alpaa_engine::sections::said;
use alpaa_ui::IconName;

use super::entries::{Does, Entry, entry};
use crate::model::{Change, Model};
use crate::strings as s;
use crate::workspace::attention;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)] // Copied: the picker ranks by this value.
pub(super) enum Activity {
    NeedsYou,
    Working,
    Waiting,
    Quiet,
}

impl Activity {
    pub(super) fn label(self) -> Option<&'static str> {
        match self {
            Self::NeedsYou => Some(said::yours_group()),
            Self::Working => Some(said::working_group()),
            Self::Waiting => Some(s::branch_waiting()),
            Self::Quiet => None,
        }
    }
}

fn activity(model: &Model, branch: &Meta) -> Activity {
    if attention::of_conversation(model, branch) > 0 {
        return Activity::NeedsYou;
    }
    match model.threads.get(&branch.id) {
        Some(t) if t.at_work() || !t.jobs.is_empty() => Activity::Working,
        Some(t) if t.running() => Activity::Waiting,
        _ => Activity::Quiet,
    }
}

pub(super) struct Branch {
    pub id: String,
    pub status: Status,
}

#[derive(PartialEq, Eq)]
pub(super) struct Status {
    /// None when the branch went away after the picker opened.
    pub activity: Option<Activity>,
    pub shown: bool,
}

impl Status {
    fn update(
        &mut self,
        meta: Option<&Meta>,
        current: Option<&str>,
        activity: impl Fn(&Meta) -> Activity,
    ) -> bool {
        let live = meta.filter(|m| m.trashed.is_none());
        let next = Self {
            activity: live.map(activity),
            shown: live.is_some_and(|m| Some(m.id.as_str()) == current),
        };
        let changed = *self != next;
        *self = next;
        changed
    }
}

pub(super) fn refresh(entries: &mut [Entry], model: &Model, change: &Change) -> bool {
    let mut branches = entries
        .iter_mut()
        .filter_map(|entry| match &mut entry.does {
            Does::OpenBranch(branch) => Some(branch),
            _ => None,
        });
    let current = model.current.as_deref();
    let activity = |m: &Meta| activity(model, m);
    match change {
        Change::Thread(id) => branches
            .find(|b| b.id == *id)
            .is_some_and(|b| b.status.update(model.meta(id), current, activity)),
        Change::Panes => branches.fold(false, |changed, b| {
            let shown = b.status.activity.is_some() && Some(b.id.as_str()) == current;
            let moved = b.status.shown != shown;
            b.status.shown = shown;
            changed || moved
        }),
        Change::List => refresh_list(branches, &model.list, current, activity),
        _ => false,
    }
}

fn refresh_list<'a>(
    branches: impl Iterator<Item = &'a mut Branch>,
    list: &[Meta],
    current: Option<&str>,
    activity: impl Fn(&Meta) -> Activity,
) -> bool {
    // A borrowed index for one snapshot update keeps a single pass over all conversations.
    let mut by_id: HashMap<_, _> = branches.map(|b| (b.id.as_str(), &mut b.status)).collect();
    let mut changed = false;
    for meta in list {
        if let Some(status) = by_id.remove(meta.id.as_str()) {
            changed |= status.update(Some(meta), current, &activity);
            if by_id.is_empty() {
                break;
            }
        }
    }
    for status in by_id.into_values() {
        changed |= status.update(None, current, &activity);
    }
    changed
}

struct Ranked<'a> {
    branch: &'a Meta,
    activity: Activity,
    number: usize,
}

fn ranked<'a>(
    members: impl Iterator<Item = &'a Meta>,
    current: Option<&str>,
    activity: impl Fn(&Meta) -> Activity,
) -> Vec<Ranked<'a>> {
    // Borrow the records. The picker needs a sortable list of just this family's rows, once.
    let mut rows: Vec<Ranked<'a>> = members
        .filter(|m| m.trashed.is_none())
        .map(|branch| Ranked {
            branch,
            activity: activity(branch),
            number: 0,
        })
        .collect();
    rows.sort_unstable_by(|a, b| {
        a.branch
            .parent
            .is_some()
            .cmp(&b.branch.parent.is_some())
            .then_with(|| a.branch.created.cmp(&b.branch.created))
            .then_with(|| a.branch.id.cmp(&b.branch.id))
    });
    for (index, row) in rows.iter_mut().enumerate() {
        row.number = index + 1;
    }
    rows.sort_unstable_by_key(|row| {
        (
            Some(row.branch.id.as_str()) != current,
            row.activity,
            std::cmp::Reverse(row.branch.updated),
            row.number,
        )
    });
    rows
}

pub(super) fn entries(model: &Model, family: &[String]) -> Vec<Entry> {
    let current = model.current.as_deref();
    let root = current
        .and_then(|id| crate::family::root_of(&model.list, id))
        .and_then(|id| model.meta(id));
    // Owned entries: the picker keeps its labels, search keys and ids after the model borrow.
    ranked(
        family.iter().filter_map(|id| model.meta(id)),
        current,
        |m| activity(model, m),
    )
    .into_iter()
    .map(|row| {
        let branch = row.branch;
        let mut label = if branch.parent.is_none() {
            s::branch_original().to_string()
        } else {
            s::branch_number().replace("{n}", &row.number.to_string())
        };
        if !branch.title.is_empty() && root.is_none_or(|root| root.title != branch.title) {
            use std::fmt::Write;
            // Appended in place: the title disambiguates renamed branches without another buffer.
            let _ = write!(label, " ({})", branch.title);
        }
        let mut item = entry(
            IconName::MessageSquare,
            label,
            None,
            Does::OpenBranch(Branch {
                // Owned by the picker; the metadata snapshot can be replaced while it is open.
                id: branch.id.clone(),
                status: Status {
                    activity: Some(row.activity),
                    shown: current == Some(branch.id.as_str()),
                },
            }),
        );
        if branch.parent.is_none() {
            // The label says Original; 1 also finds it like the numbers shown in the thread.
            item.key.push_str(" 1");
            item.strong.push_str(" 1");
        }
        item
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_and_active_branches_come_first_with_creation_order_numbers() {
        let member = |id: &str, created, updated, trashed| {
            let mut m = alpaa_engine::conversations::fresh(
                id.into(),
                None,
                None,
                String::new(),
                Vec::new(),
            );
            m.created = created;
            m.updated = updated;
            m.trashed = trashed;
            m
        };
        let members = [
            member("at-rest", 2, 9, None),
            member("running", 3, 5, None),
            member("current", 1, 1, None),
            member("needs-reply", 4, 7, None),
            member("trashed", 5, 10, Some(11)),
        ];
        let rows = ranked(members.iter(), Some("current"), |m| match m.id.as_str() {
            "running" => Activity::Working,
            "needs-reply" | "trashed" => Activity::NeedsYou,
            _ => Activity::Quiet,
        });
        let visible: Vec<_> = rows
            .iter()
            .map(|r| (r.branch.id.as_str(), r.number))
            .collect();
        assert_eq!(
            visible,
            [
                ("current", 1),
                ("needs-reply", 4),
                ("running", 3),
                ("at-rest", 2)
            ]
        );
    }

    #[test]
    fn an_external_trash_disables_only_its_own_row_and_updates_the_current_branch() {
        let meta = |id: &str| {
            alpaa_engine::conversations::fresh(id.into(), None, None, String::new(), Vec::new())
        };
        let mut list = [meta("first"), meta("second"), meta("third")];
        let mut rows = ["first", "second", "third"].map(|id| Branch {
            id: id.into(),
            status: Status {
                activity: Some(Activity::Quiet),
                shown: id == "first",
            },
        });
        list[0].trashed = Some(1);
        assert!(refresh_list(rows.iter_mut(), &list, Some("second"), |_| {
            Activity::Working
        }));
        assert_eq!(rows[0].id, "first");
        assert!(rows[0].status.activity.is_none() && !rows[0].status.shown);
        assert_eq!(rows[1].id, "second");
        assert!(rows[1].status.activity == Some(Activity::Working) && rows[1].status.shown);
        assert_eq!(rows[2].id, "third");
        assert!(rows[2].status.activity == Some(Activity::Working) && !rows[2].status.shown);
    }
}
