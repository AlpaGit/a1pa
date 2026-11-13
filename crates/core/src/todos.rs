//! The agent's own list of what it does in a turn: Claude Code's task list (its `TaskCreate` and
//! `TaskUpdate` tools, and the older `TodoWrite`), Codex's plan (`turn/plan/updated`), an ACP
//! agent's plan (its `plan` update), read into one shape, shown as a discreet card that is
//! checked as it goes.

use std::collections::HashMap;

use serde_json::Value;

/// One step of the list. Cloned: a short text, told to the interfaces at each change.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Todo {
    /// What the step is, in the agent's words.
    pub text: String,
    pub state: TodoState,
    /// What the step is while at work, when the agent says it (Claude Code's `activeForm`:
    /// "Running the tests" for "Run the tests").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doing: Option<String>,
}

impl Todo {
    /// The step's words as a card shows them: those the agent gave for it at work while it is,
    /// else its own.
    pub fn words(&self) -> &str {
        match (self.state, self.doing.as_deref()) {
            (TodoState::Doing, Some(doing)) => doing,
            _ => &self.text,
        }
    }
}

/// Where a step stands.
// Copy: a tag, compared by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TodoState {
    Pending,
    Doing,
    Done,
}

impl TodoState {
    /// A state as each agent documents it (`pending`, `in_progress` or Codex's `inProgress`,
    /// `completed`). One a newer agent adds shows as to do: the step stays in sight, never
    /// checked on a guess.
    fn read(s: Option<&str>) -> TodoState {
        match s {
            Some("in_progress" | "inProgress") => TodoState::Doing,
            Some("completed") => TodoState::Done,
            _ => TodoState::Pending,
        }
    }
}

/// The words under `key` of `input`, trimmed, when there are any. Owned: kept by the card.
fn words_at(input: &Value, key: &str) -> Option<String> {
    let s = input[key].as_str()?.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// The list in `entries`, each step's text under `text_key`, its words at work under
/// `doing_key` when the agent gives them, and its state under `status`; steps with no text are
/// left out. Allocated: the list.
fn read(entries: &Value, text_key: &str, doing_key: Option<&str>) -> Option<Vec<Todo>> {
    let list = entries.as_array()?;
    Some(
        list.iter()
            .filter_map(|e| {
                Some(Todo {
                    text: words_at(e, text_key)?,
                    state: TodoState::read(e["status"].as_str()),
                    doing: doing_key.and_then(|k| words_at(e, k)),
                })
            })
            .collect(),
    )
}

/// Claude Code's task list, as its tools build it over a session: `TaskCreate` (a subject and
/// its `activeForm`; its id comes in its result, "Task #3 created successfully: ..."),
/// `TaskUpdate` (by `taskId`, a `status`, `deleted` taking it out, or a new `subject` or
/// `activeForm`), and the older `TodoWrite` (the whole list at once, `todos` of `content`,
/// `activeForm` and `status`).
#[derive(Debug, Default)]
pub struct ClaudeTasks {
    /// The `TaskCreate` calls waiting for their result, by tool use id: their subject, and their
    /// words at work.
    asked: HashMap<String, (String, Option<String>)>,
    /// The tasks known, by their id, in the order they were made.
    tasks: Vec<(String, Todo)>,
}

impl ClaudeTasks {
    /// Tool call `use_id` of `tool` with `input`; the list as it now stands when it changed.
    pub fn call(&mut self, use_id: &str, tool: &str, input: &Value) -> Option<Vec<Todo>> {
        match tool {
            "TodoWrite" => {
                let list = read(&input["todos"], "content", Some("activeForm"))?;
                // Cloned: the list is kept for the updates that follow, and told.
                self.tasks = list
                    .iter()
                    .enumerate()
                    .map(|(k, t)| ((k + 1).to_string(), t.clone()))
                    .collect();
                Some(list)
            }
            "TaskCreate" => {
                if let Some(subject) = words_at(input, "subject") {
                    // Owned: kept until the call's result gives the task its id.
                    self.asked
                        .insert(use_id.to_string(), (subject, words_at(input, "activeForm")));
                }
                None
            }
            "TaskUpdate" => {
                // Its id as a string, or a number from a model that wrote one. Owned: compared
                // with the ids kept.
                let id = match &input["taskId"] {
                    Value::String(s) => s.trim().to_string(),
                    Value::Number(n) => n.to_string(),
                    _ => return None,
                };
                let k = self.tasks.iter().position(|(t, _)| *t == id)?;
                if input["status"] == "deleted" {
                    self.tasks.remove(k);
                } else {
                    let task = &mut self.tasks[k].1;
                    if let Some(status) = input["status"].as_str() {
                        task.state = TodoState::read(Some(status));
                    }
                    if let Some(subject) = words_at(input, "subject") {
                        task.text = subject;
                        // Words at work said for the old subject would speak of another step.
                        task.doing = None;
                    }
                    if let Some(doing) = words_at(input, "activeForm") {
                        task.doing = Some(doing);
                    }
                }
                Some(self.list())
            }
            _ => None,
        }
    }

    /// The result `text` of tool call `use_id`; the list as it now stands when it changed (a
    /// task made).
    pub fn result(&mut self, use_id: &str, text: &str) -> Option<Vec<Todo>> {
        let (subject, doing) = self.asked.remove(use_id)?;
        let digits = text.trim_start().strip_prefix("Task #")?;
        let end = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        let id = digits.get(..end).filter(|d| !d.is_empty())?;
        // Owned: the task keeps its id and words for the updates that follow.
        self.tasks.push((
            id.to_string(),
            Todo {
                text: subject,
                state: TodoState::Pending,
                doing,
            },
        ));
        Some(self.list())
    }

    /// The list as it stands. Cloned: the event owns it.
    fn list(&self) -> Vec<Todo> {
        self.tasks.iter().map(|(_, t)| t.clone()).collect()
    }
}

/// Codex's plan, from `turn/plan/updated` (`plan`, each `step` and `status`).
pub fn from_codex_plan(params: &Value) -> Option<Vec<Todo>> {
    read(&params["plan"], "step", None)
}

/// An ACP agent's plan, from its `plan` session update (`entries`, each `content` and `status`).
pub fn from_acp_plan(update: &Value) -> Option<Vec<Todo>> {
    read(&update["entries"], "content", None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn steps(l: Option<Vec<Todo>>) -> Vec<(String, TodoState)> {
        l.unwrap_or_default()
            .into_iter()
            .map(|t| (t.text, t.state))
            .collect()
    }

    /// Claude Code's tasks, as its tools make them: each made by its call and given its id by
    /// its result, then updated by that id, renamed, deleted.
    #[test]
    fn claude_codes_tasks_build_the_list_by_their_ids() {
        let mut tasks = ClaudeTasks::default();
        let make = |t: &mut ClaudeTasks, use_id: &str, subject: &str, n: u32| {
            let input = json!({"subject": subject, "activeForm": "Doing it"});
            assert_eq!(t.call(use_id, "TaskCreate", &input), None);
            t.result(
                use_id,
                &format!("Task #{n} created successfully: {subject}"),
            )
        };
        make(&mut tasks, "u1", "Read the parser", 1);
        assert_eq!(
            make(&mut tasks, "u2", "Fix it", 2).map(|l| l.len()),
            Some(2)
        );
        let done = json!({"taskId": "1", "status": "completed"});
        assert_eq!(
            steps(tasks.call("u3", "TaskUpdate", &done))[0].1,
            TodoState::Done
        );
        let renamed = json!({"taskId": 2, "status": "in_progress", "subject": "Fix the empty input",
            "activeForm": "Fixing the empty input"});
        let now = tasks.call("u4", "TaskUpdate", &renamed).unwrap_or_default();
        assert_eq!(
            (now[1].text.as_str(), now[1].state, now[1].words()),
            (
                "Fix the empty input",
                TodoState::Doing,
                "Fixing the empty input"
            ),
            "at work, its words at work"
        );
        assert_eq!(now[0].words(), "Read the parser", "done, its own words");
        let unknown = json!({"taskId": "9", "status": "completed"});
        assert_eq!(tasks.call("u5", "TaskUpdate", &unknown), None);
        let deleted = json!({"taskId": "1", "status": "deleted"});
        assert_eq!(steps(tasks.call("u6", "TaskUpdate", &deleted)).len(), 1);
        assert_eq!(
            tasks.result("u7", "Task #3 created successfully: x"),
            None,
            "not asked"
        );
    }

    #[test]
    fn each_agents_list_reads_into_one_shape() {
        let claude = json!({"todos": [
            {"content": "Read the parser", "status": "completed", "activeForm": "Reading"},
            {"content": "Fix the bug", "status": "in_progress", "activeForm": "Fixing"},
            {"content": " ", "status": "pending"},
            {"content": "Run the tests", "status": "pending"},
        ]});
        let mut tasks = ClaudeTasks::default();
        let list = tasks.call("u0", "TodoWrite", &claude);
        assert_eq!(
            list.as_ref()
                .map(|l| l.iter().map(Todo::words).collect::<Vec<_>>()),
            Some(vec!["Read the parser", "Fixing", "Run the tests"])
        );
        assert_eq!(
            steps(list),
            [
                ("Read the parser".to_string(), TodoState::Done),
                ("Fix the bug".to_string(), TodoState::Doing),
                ("Run the tests".to_string(), TodoState::Pending),
            ]
        );
        assert_eq!(tasks.call("u1", "Read", &claude), None);
        let codex = json!({"plan": [{"step": "Look", "status": "inProgress"}]});
        assert_eq!(
            steps(from_codex_plan(&codex)),
            [("Look".to_string(), TodoState::Doing)]
        );
        let acp =
            json!({"entries": [{"content": "Ship", "priority": "high", "status": "completed"}]});
        assert_eq!(
            steps(from_acp_plan(&acp)),
            [("Ship".to_string(), TodoState::Done)]
        );
    }
}
