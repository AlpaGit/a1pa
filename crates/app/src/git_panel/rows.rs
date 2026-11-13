//! The rows of the changes list, and the words and icons written for the user.

use std::path::Path;

use alpaa_engine::git::{Change as FileChange, ChangeKind, GitError, Next, Op, Phase, Status};
use alpaa_ui::{IconName, IconSize, OneLine, StyledExt, TextSize, Theme, size, space};
use gpui::{
    InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder, svg,
};

use crate::strings as s;

/// One file of the changes: its kind, its name then its folder, its lines.
pub(super) fn change_row(c: &FileChange, theme: &Theme) -> gpui::AnyElement {
    let letter = match c.kind {
        ChangeKind::Added => "A",
        ChangeKind::Modified => "M",
        ChangeKind::Deleted => "D",
        ChangeKind::Renamed => "R",
        ChangeKind::TypeChanged => "T",
        ChangeKind::Untracked => "U",
        ChangeKind::Conflicted => "!",
    };
    let trimmed = c.path.trim_end_matches('/');
    let (dir, name) = match trimmed.rsplit_once('/') {
        Some((d, n)) => (
            d.to_string(),
            if c.path.ends_with('/') {
                format!("{n}/")
            } else {
                n.to_string()
            },
        ),
        None => (String::new(), c.path.clone()),
    };
    // Each count as drawn, in its own color (made per row drawn, a few bytes): a zero is not
    // written ("+5" alone for a new file).
    let added = c.added.filter(|a| *a > 0).map(|a| format!("+{a}"));
    let removed = c.removed.filter(|r| *r > 0).map(|r| format!("\u{2212}{r}"));
    let lines = (added.is_some() || removed.is_some()).then(|| {
        div()
            .flex_none()
            .flex()
            .gap(space::S1)
            // A share of the theme's font name.
            .font_family(theme.font_mono.clone())
            .text_scale(TextSize::Xs)
            .children(added.map(|a| div().text_color(theme.success).child(a)))
            .children(removed.map(|r| div().text_color(theme.danger).child(r)))
    });
    div()
        .id(SharedString::from(format!("git-change-{}", c.path)))
        .w_full()
        .h(size::CONTROL_SM)
        .flex()
        .items_center()
        .gap(space::S2)
        .px(space::S2)
        // A conflict is the one state that must catch the eye; a staged file reads in full.
        .child(
            div()
                .w(space::S4)
                .flex_none()
                .font_family(theme.font_mono.clone())
                .text_scale(TextSize::Xs)
                .text_color(match c.kind {
                    ChangeKind::Conflicted => theme.danger,
                    _ if c.staged => theme.text,
                    _ => theme.text_faint,
                })
                .child(letter),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap(space::S2)
                // A long name is cut too, after its folder has given way: the counts keep their
                // place at the end of the row.
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text)
                        .child(OneLine::new(name)),
                )
                // The folder takes what the name leaves, nothing if it leaves nothing.
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(OneLine::new(dir)),
                ),
        )
        .children(lines)
        .into_any_element()
}

/// A message when the user typed none: what changed, briefly.
pub(super) fn default_message(changes: &[FileChange]) -> String {
    let names: Vec<&str> = changes
        .iter()
        .map(|c| {
            c.path
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(&c.path)
        })
        .collect();
    let shown = names.iter().take(3).copied().collect::<Vec<_>>().join(", ");
    match names.len() {
        0..=3 => s::git_default_message().replace("{files}", &shown),
        n => s::git_default_message_more()
            .replace("{files}", &shown)
            .replace("{n}", &(n - 3).to_string()),
    }
}

/// The name a folder goes by.
pub fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// What the action says; Integrate names the branch a copy's work goes into (`into`).
pub(super) fn next_label(next: Next, into: Option<&str>) -> SharedString {
    match next {
        Next::Commit => s::git_commit().into(),
        Next::CommitPush => s::git_commit_push().into(),
        Next::Push => s::git_push().into(),
        Next::Publish => s::git_publish().into(),
        Next::Pull => s::git_pull().into(),
        // Allocated: the label, once per frame it shows.
        Next::Integrate => match into {
            Some(b) => s::git_integrate_into().replace("{branch}", b).into(),
            None => s::git_integrate().into(),
        },
    }
}

/// What the action does, in a sentence: its tooltip.
pub(super) fn next_hint(next: Next) -> &'static str {
    match next {
        Next::Commit => s::git_commit_hint(),
        Next::CommitPush => s::git_commit_push_hint(),
        Next::Push => s::git_push_hint(),
        Next::Publish => s::git_publish_hint(),
        Next::Pull => s::git_pull_hint(),
        Next::Integrate => s::git_integrate_hint(),
    }
}

/// Up for what leaves for the remote, down for what comes from it.
pub(super) fn next_icon(next: Next) -> IconName {
    match next {
        Next::Commit => IconName::Check,
        Next::CommitPush | Next::Push | Next::Publish => IconName::ArrowUp,
        Next::Pull => IconName::ArrowDown,
        Next::Integrate => IconName::GitMerge,
    }
}

/// The action running, as the action's place says it meanwhile.
pub(super) fn busy_label(op: &Op, phase: Option<Phase>, status: &Status) -> String {
    // The step a long action is at says more than its name: a commit and push goes from
    // staging to its hooks to the push.
    if let Some(phase) = phase {
        return match phase {
            Phase::Staging => s::git_staging(),
            Phase::Committing => s::git_committing(),
            Phase::Pushing => s::git_pushing(),
            Phase::Pulling => s::git_pulling(),
            Phase::Integrating => s::git_integrating(),
        }
        .to_string();
    }
    let what = match op {
        Op::Commit(_) => s::git_commit(),
        Op::CommitPush(_) => s::git_commit_push(),
        Op::Push if status.upstream.is_none() => s::git_publish(),
        Op::Push => s::git_push(),
        Op::Pull => s::git_pull(),
        Op::Fetch | Op::Refresh => s::git_refresh(),
        Op::Switch(_) | Op::Create(_) | Op::UndoCreate { .. } => s::git_switching(),
        Op::Init => s::git_init(),
        Op::Abort => s::git_abort(),
        Op::Restore(_) | Op::Recommit(_) | Op::BringBack { .. } | Op::Unsync(_) => {
            return s::git_restoring().to_string();
        }
        Op::PushOver(_) => alpaa_engine::git_sync::said::push_over(),
        Op::Integrate => s::git_integrate(),
        Op::Uncommit(_) => s::unusual_undo(),
        Op::SetAside { .. } => s::heavy_trash(),
    };
    s::git_busy().replace("{op}", what)
}

/// A failure in the user's words, or git's own.
pub(super) fn error_text(e: &GitError) -> String {
    match e {
        GitError::NoRemote => s::git_no_remote().to_string(),
        GitError::NoUpstream => s::git_no_upstream().to_string(),
        GitError::Timeout => s::git_timeout().to_string(),
        GitError::NotInstalled => s::git_not_installed().to_string(),
        GitError::Conflicts => s::git_conflicts_error().to_string(),
        GitError::NotPushed(why) => s::git_not_pushed().replace("{why}", &error_text(why)),
        GitError::Moved => s::git_moved().to_string(),
        GitError::BranchMoved(branch) => s::git_branch_moved().replace("{branch}", branch),
        GitError::Unread => s::git_unread().to_string(),
        GitError::Locked => s::git_locked().to_string(),
        GitError::NotIntegrated(files) => {
            s::git_not_integrated().replace("{files}", &files.join(", "))
        }
        GitError::OtherBranch(branch) => s::git_other_branch().replace("{branch}", branch),
        GitError::NotACopy => s::git_not_a_copy().to_string(),
        GitError::MainChanged => s::git_main_changed().to_string(),
        GitError::MidOperation => s::git_mid_operation().to_string(),
        GitError::Trashed => s::heavy_already_trashed().to_string(),
        // Allocated, as each arm: the sentence shown, once per failure.
        GitError::PlaceTaken => s::heavy_place_taken().to_string(),
        GitError::NotAnEntry(path) => s::heavy_not_an_entry().replace("{path}", path),
        GitError::Tracked(path) => s::heavy_tracked().replace("{path}", path),
        GitError::System(why) => s::git_system().replace("{why}", why),
        GitError::Offline(words) => s::git_offline().replace("{why}", words),
        GitError::Hook(said) => s::git_hook()
            .replace("{hook}", &said.hook)
            .replace("{why}", &said.words),
        GitError::Stays(None) => s::git_stays().to_string(),
        GitError::Stays(Some(words)) => s::git_stays_words().replace("{why}", words),
        GitError::Stopped => s::git_stopped().to_string(),
        GitError::NotBack(file) => alpaa_engine::git_sync::said::not_back().replace("{file}", file),
        GitError::NextSync => s::git_next_sync().to_string(),
        GitError::Failed(text) => text.clone(),
    }
}

/// What is left to commit, to pull and to push, where there is any.
pub fn counts(status: &Status) -> Vec<(IconName, usize)> {
    [
        (IconName::Pencil, status.changes.len()),
        (IconName::ArrowDown, status.behind as usize),
        (IconName::ArrowUp, status.ahead as usize),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .collect()
}

/// The counts, each a faint icon and its number, as the title bar and the folders menu show them.
/// Inside an element of `group`, they brighten with it when it is hovered.
pub fn counts_row(
    counts: &[(IconName, usize)],
    theme: &Theme,
    group: Option<&'static str>,
) -> gpui::AnyElement {
    let (faint, bright) = (theme.text_faint, theme.text);
    div()
        .flex()
        .items_center()
        .gap(space::S2)
        .text_scale(TextSize::Xs)
        .text_color(faint)
        .when_some(group, |d, g| d.group_hover(g, |s| s.text_color(bright)))
        .children(counts.iter().map(|(icon, n)| {
            div()
                .flex()
                .items_center()
                .gap(space::S1)
                .child(
                    // An svg rather than an `Icon`, so it can follow the group's hover.
                    svg()
                        .path(icon.path())
                        .size(IconSize::Sm.pixels())
                        .flex_none()
                        .text_color(faint)
                        .when_some(group, |s, g| s.group_hover(g, |s| s.text_color(bright))),
                )
                .child(n.to_string())
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str) -> FileChange {
        FileChange {
            path: path.into(),
            kind: ChangeKind::Modified,
            staged: false,
            added: None,
            removed: None,
            from: None,
        }
    }

    #[test]
    fn a_message_from_what_changed() {
        assert_eq!(default_message(&[change("src/a.rs")]), "Update a.rs");
        let many: Vec<FileChange> = ["a", "b", "c", "d", "docs/"]
            .iter()
            .map(|p| change(p))
            .collect();
        assert_eq!(default_message(&many), "Update a, b, c and 2 more");
    }

    #[test]
    fn what_is_left_to_do_reads_in_singular_and_plural_without_zeros() {
        let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::Fr);
        assert_eq!(s::git_summary(1, 0, 0), "1 fichier modifié");
        assert_eq!(
            s::git_summary(3, 1, 2),
            "3 fichiers modifiés, 1 commit à récupérer, 2 commits à pousser"
        );
        assert_eq!(s::git_summary(0, 0, 1), "1 commit à pousser");
        assert_eq!(s::git_summary(0, 0, 0), "rien en attente");
        assert_eq!(s::git_staged_only(1), "Seul le fichier indexé partira.");
    }

    #[test]
    fn a_push_that_failed_after_its_commit_says_the_commit_is_made() {
        let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::Fr);
        let e = GitError::NotPushed(Box::new(GitError::Failed("rejected".into())));
        assert_eq!(
            error_text(&e),
            "Commit fait, mais le push n'est pas passé : rejected"
        );
    }
}
