//! A connector's own settings from the terminal (docs/CONNECTORS.md §1.5), opened from the
//! palette: an account's program, folder and arguments, an agent's command line, then the
//! variables and the models added or named, a line each. Enter saves them as the window's editor
//! does (`alpaa_engine::instance`), Escape leaves them as they were. The terminal is sent no
//! variable's value: a name typed alone keeps the one the computer has.

use alpaa_engine::config::{ConnectorConfig, ConnectorKind};
use alpaa_engine::instance::InstanceEdit;
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::dialog_keys::edit_field;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// A line of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstanceField {
    Program,
    Folder,
    Args,
    Env,
    Models,
}

/// The dialog: which connector, its lines, the one with the keys.
pub struct InstanceDialog {
    pub id: String,
    pub name: String,
    pub account: bool,
    /// The agent's "command" is a server's address (OpenCode's server).
    pub address: bool,
    pub program: Composer,
    pub folder: Composer,
    pub args: Composer,
    pub env: Composer,
    pub models: Composer,
    pub at: InstanceField,
    /// The variables hidden on screen, as they were, and the names the connector had.
    sensitive: Vec<String>,
    had: Vec<String>,
    /// The models' lines as they were, and their line as shown: unchanged, they go back as
    /// they were (a name may hold a comma).
    models_were: (String, String),
    /// Each line as it opened (program, folder, arguments, variables, models): one left as it was
    /// takes, at the save, what the settings say then (a change made meanwhile elsewhere stays).
    opened: [String; 5],
}

impl InstanceDialog {
    /// The dialog on connector `c`'s settings as they are.
    pub fn of(c: &ConnectorConfig) -> InstanceDialog {
        let edit = InstanceEdit::of(c);
        // Owned: each line keeps its text while the dialog is open (a few words).
        let names: Vec<String> = edit.env.iter().map(|(n, _)| n.clone()).collect();
        // Allocated: the models on one line, made once when the dialog opens.
        let models = edit
            .models
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        // Owned: the lines as they open, to tell those left as they were at the save.
        let opened = [
            edit.program.clone(),
            edit.folder.clone(),
            edit.args.clone(),
            names.join(" "),
            models.clone(),
        ];
        InstanceDialog {
            opened,
            // Owned: the dialog keeps which connector it edits, and its name for the title.
            id: c.id.clone(),
            name: c.name.clone(),
            account: c.kind.is_account(),
            address: alpaa_engine::agents::speaks_http(c),
            program: Composer::with(&edit.program),
            folder: Composer::with(&edit.folder),
            args: Composer::with(&edit.args),
            // Allocated: the names on one line, once when the dialog opens.
            env: Composer::with(&names.join(" ")),
            models: Composer::with(&models),
            at: InstanceField::Program,
            sensitive: edit.sensitive,
            had: names,
            models_were: (edit.models, models),
        }
    }

    /// Its lines, in order: an agent has its command line, the variables and the models.
    pub fn fields(&self) -> &'static [InstanceField] {
        use InstanceField::*;
        if self.account {
            &[Program, Folder, Args, Env, Models]
        } else {
            &[Program, Env, Models]
        }
    }

    fn step(&mut self, by: isize) {
        let all = self.fields();
        let at = all.iter().position(|f| *f == self.at).unwrap_or(0) as isize;
        self.at = all[(at + by).rem_euclid(all.len() as isize) as usize];
    }

    pub fn field(&self, f: InstanceField) -> &Composer {
        match f {
            InstanceField::Program => &self.program,
            InstanceField::Folder => &self.folder,
            InstanceField::Args => &self.args,
            InstanceField::Env => &self.env,
            InstanceField::Models => &self.models,
        }
    }

    pub(super) fn field_mut(&mut self) -> &mut Composer {
        match self.at {
            InstanceField::Program => &mut self.program,
            InstanceField::Folder => &mut self.folder,
            InstanceField::Args => &mut self.args,
            InstanceField::Env => &mut self.env,
            InstanceField::Models => &mut self.models,
        }
    }

    /// What the lines say, as the engine takes it: each variable `NAME=value`, or a name alone
    /// that keeps its value; one added is hidden on screen first, as in the window.
    /// The lines' texts, in the order of `opened`.
    fn texts(&self) -> [&str; 5] {
        [
            &self.program.text,
            &self.folder.text,
            &self.args.text,
            &self.env.text,
            &self.models.text,
        ]
    }

    /// What the save sends: the lines changed, and for each line left as it opened, what the
    /// connector's settings say now (`fresh`, None: the connector is gone).
    pub fn edit_over(&self, fresh: Option<InstanceEdit>) -> InstanceEdit {
        let mut edit = self.edit();
        let Some(fresh) = fresh else {
            return edit;
        };
        let same: Vec<bool> = self
            .texts()
            .iter()
            .zip(&self.opened)
            .map(|(now, was)| *now == was.as_str())
            .collect();
        if same[0] {
            edit.program = fresh.program;
        }
        if same[1] {
            edit.folder = fresh.folder;
        }
        if same[2] {
            edit.args = fresh.args;
        }
        if same[3] {
            edit.env = fresh.env;
            edit.sensitive = fresh.sensitive;
        }
        if same[4] {
            edit.models = fresh.models;
        }
        edit
    }

    pub fn edit(&self) -> InstanceEdit {
        // Allocated: the edit owns what it carries to the engine (once per save).
        let env: Vec<(String, Option<String>)> = alpaa_engine::agents::words(&self.env.text)
            .into_iter()
            .map(|w| match w.split_once('=') {
                Some((name, value)) => (name.trim().to_string(), Some(value.to_string())),
                None => (w.trim().to_string(), None),
            })
            .filter(|(name, _)| !name.is_empty())
            .collect();
        // Copied: the names hidden that are still there, and the new ones (a few short names).
        let mut sensitive: Vec<String> = self
            .sensitive
            .iter()
            .filter(|s| env.iter().any(|(n, _)| n == *s))
            .cloned()
            .collect();
        for (name, _) in &env {
            if !self.had.contains(name) && !sensitive.contains(name) {
                sensitive.push(name.clone());
            }
        }
        // Copied: the lines stay in the dialog until it closes; the edit owns its own.
        InstanceEdit {
            program: self.program.text.clone(),
            folder: self.folder.text.clone(),
            args: self.args.text.clone(),
            env,
            sensitive,
            models: if self.models.text == self.models_were.1 {
                self.models_were.0.clone()
            } else {
                self.models.text.replace(',', "\n")
            },
        }
    }
}

impl<P: Port> App<P> {
    /// Opens connector `id`'s own settings.
    pub(super) fn open_instance(&mut self, id: &str) {
        let Some(v) = self.connectors.iter().find(|v| v.config.id == id) else {
            return;
        };
        self.overlay = Some(Overlay::Instance(Box::new(InstanceDialog::of(&v.config))));
    }

    /// A key in the dialog.
    pub(super) fn instance_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Instance(d)) = &mut self.overlay else {
            return;
        };
        match k.code {
            KeyCode::Tab | KeyCode::Down => d.step(1),
            KeyCode::BackTab | KeyCode::Up => d.step(-1),
            KeyCode::Esc => self.overlay = None,
            KeyCode::Enter => {
                // The connector as it is now: what another front end changed meanwhile stays.
                let fresh = self
                    .connectors
                    .iter()
                    .find(|v| v.config.id == d.id)
                    .map(|v| InstanceEdit::of(&v.config));
                let edit = d.edit_over(fresh);
                // Owned: the command carries the connector's id.
                let id = d.id.clone();
                self.overlay = None;
                self.port.edit_instance(&id, edit);
            }
            _ => {
                edit_field(d.field_mut(), k, ctrl);
            }
        }
    }
}

/// The connectors whose own settings the palette offers: the accounts and the agents.
pub fn editable(kind: ConnectorKind) -> bool {
    kind.is_account() || kind == ConnectorKind::Agent
}

#[cfg(test)]
mod tests {
    use alpaa_engine::config::{AgentSettings, ConnectorKind};

    use super::*;

    /// A save sends the lines changed; a line left as it opened takes what the settings say at
    /// the save, so a change made in the window meanwhile is not undone.
    #[test]
    fn a_line_left_as_it_was_keeps_a_change_made_elsewhere() {
        let mut c = crate::app::tests::connector("kiro", ConnectorKind::Agent, "Kiro", None).config;
        c.agent = Some(AgentSettings {
            command: "kiro-cli".into(),
            args: vec!["acp".into()],
            ..Default::default()
        });
        let mut d = InstanceDialog::of(&c);
        d.env.text = "KIRO_API_KEY=k".into();
        // Meanwhile, the window changed its command.
        if let Some(a) = c.agent.as_mut() {
            a.command = "kiro-v2".into();
        }
        let edit = d.edit_over(Some(InstanceEdit::of(&c)));
        assert_eq!(edit.program, "kiro-v2 acp");
        assert_eq!(
            edit.env,
            [("KIRO_API_KEY".to_string(), Some("k".to_string()))]
        );
        // The command changed here too: this one goes.
        d.program.text = "kiro-cli acp --v".into();
        assert_eq!(
            d.edit_over(Some(InstanceEdit::of(&c))).program,
            "kiro-cli acp --v"
        );
    }
}
