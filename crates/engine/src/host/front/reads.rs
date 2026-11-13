//! The reads that wait longer than a quick question (`ASK`): each asks the host and waits for its
//! answer within its own bound, the command line's, a network read's, a journal's.

use std::time::Duration;

use super::Front;
use crate::host::commands::Command;

/// How long the command line waits for one of its reads or its child (`cli_reply_read`).
const CLI_WAIT: Duration = Duration::from_secs(30);

impl Front {
    /// The command line's reads and its child (`command_line`), with a wait of their own: a
    /// conversation's journal is opened for them, a child is made. None: no answer in time,
    /// never "no such conversation" (that is `Some(None)`).
    pub fn cli_reply_read(
        &self,
        id: String,
        after: Option<u64>,
    ) -> Option<Option<crate::command_line::Reply>> {
        self.ask_within(Command::cli_reply { id, after }, CLI_WAIT)
    }

    pub fn cli_tail_read(
        &self,
        id: String,
        n: u64,
    ) -> Option<Option<Vec<crate::command_line::Logged>>> {
        self.ask_within(Command::cli_tail { id, n }, CLI_WAIT)
    }

    pub fn cli_child_read(
        &self,
        parent: String,
        text: String,
        folders: Vec<std::path::PathBuf>,
        pick: Option<alpaa_core::Pick>,
        preset: Option<String>,
    ) -> Option<Result<crate::command_line::Started, String>> {
        self.ask_within(
            Command::cli_child {
                parent,
                text,
                folders,
                pick,
                preset,
            },
            CLI_WAIT,
        )
    }

    pub fn cli_mail_read(
        &self,
        from: String,
        to: String,
        text: String,
    ) -> Option<Result<String, String>> {
        self.ask_within(Command::cli_mail { from, to, text }, CLI_WAIT)
    }

    pub fn cli_send_read(&self, id: String, text: String) -> Option<Option<u64>> {
        self.ask_within(Command::cli_send { id, text }, CLI_WAIT)
    }

    pub fn cli_stop_read(
        &self,
        id: String,
        from: Option<String>,
    ) -> Option<Result<String, String>> {
        self.ask_within(Command::cli_stop { id, from }, CLI_WAIT)
    }

    /// The ACP registry's agents, as the host reads them on the network: its wait is that read's
    /// (two minutes at most), not a quick question's.
    pub fn registry_read(&self) -> Option<Result<Vec<crate::agents::registry::Listed>, String>> {
        self.ask_within(Command::registry {}, Duration::from_secs(130))
    }

    /// Issue or pull request `number` of `folder`'s forge (`Command::forge_item`): its CLI goes to
    /// the network, twice for a pull request, each bounded at 60 s.
    pub fn forge_item_read(
        &self,
        folder: std::path::PathBuf,
        number: u64,
    ) -> Option<Result<(String, String), crate::forge::ForgeError>> {
        self.ask_within(
            Command::forge_item { folder, number },
            Duration::from_secs(130),
        )
    }

    /// Conversation `id` exported (`Command::export`): a long conversation, on a cold disk, takes
    /// more than a quick question's wait. None: no answer; Some(None): it did not open.
    pub fn export_read(
        &self,
        id: String,
        format: crate::export::Format,
        steps: bool,
    ) -> Option<Option<String>> {
        self.ask_within(
            Command::export { id, format, steps },
            Duration::from_secs(600),
        )
    }

    /// The history (`Command::recall`): thousands of pages read from cold journals may take more
    /// than a quick question's wait.
    pub fn recall_read(&self, query: String, limit: usize) -> Option<crate::history::Recall> {
        self.ask_within(Command::recall { query, limit }, Duration::from_secs(30))
    }

    /// The messages sent in a conversation (`Command::sent_in`): read from its journal, as the
    /// history is, not a quick question's wait.
    pub fn sent_in_read(
        &self,
        id: String,
        query: String,
        limit: usize,
    ) -> Option<crate::goto::Sents> {
        self.ask_within(
            Command::sent_in { id, query, limit },
            Duration::from_secs(30),
        )
    }

    /// What the machine runs for the conversations (`Command::machine`): a list of processes
    /// read on a busy machine, not a quick question's wait.
    pub fn machine_read(&self) -> Option<crate::machine::Machine> {
        self.ask_within(Command::machine {}, Duration::from_secs(10))
    }

    /// The files an `@` finds (`Command::files_in`): a first listing of a large folder reads it
    /// whole, not a quick question's wait.
    pub fn files_in_read(
        &self,
        id: String,
        query: String,
        most: usize,
    ) -> Option<crate::plus::files::Offered> {
        self.ask_within(
            Command::files_in { id, query, most },
            Duration::from_secs(30),
        )
    }

    /// The text of a message sent (`Command::sent_text`), as `sent_in_read` waits: None, no
    /// answer or no such message alike.
    pub fn sent_text_read(&self, id: String, first: u64) -> Option<String> {
        self.ask_within(Command::sent_text { id, first }, Duration::from_secs(30))
            .flatten()
    }

    /// A working copy made for conversation `id` (`Command::work_in_copy`): a quiet fetch, a
    /// checkout and its setup's commands, each bounded (`copies`), not a quick question's wait.
    pub fn copy_read(
        &self,
        id: String,
        from: crate::copies::CopyFrom,
    ) -> Option<Result<crate::copies::Made, crate::copies::CopyFailed>> {
        self.ask_within(
            Command::work_in_copy { id, from },
            Duration::from_secs(3_600),
        )
    }

    /// The setup a copy held runs (`Command::prepare_copy`): its commands' wait, as above.
    pub fn copy_prepare_read(
        &self,
        id: String,
    ) -> Option<Result<Vec<crate::copies::StepFailed>, crate::copies::CopyFailed>> {
        self.ask_within(Command::prepare_copy { id }, Duration::from_secs(3_600))
    }
}
