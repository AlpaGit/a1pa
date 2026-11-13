//! Whether a command a reply writes is one the registry knows (item 16 of the third list of
//! reprises): a reply that names `/review` in inline code offers it in one click, inserted in the
//! field without being sent. a1pa's own commands, the user's templates and the commands the
//! conversation's CLI offers there, as a line typed in the field would run them (the order and the
//! rules of `typed`, without expanding a template; `Cli::runs`); anything else stays code.

use alpaa_connectors::OfferedCommand;

use super::{Cli, Cmd, Template, command_word};

/// Whether `line`, as a reply writes it in inline code, runs as one of a1pa's commands, a
/// template, or a command of the CLI `cli` (`/usr/bin`, `//`, an unknown word: no).
pub fn known(line: &str, templates: &[Template], cli: Cli) -> bool {
    let line = line.trim();
    if line.contains('\n') || line.starts_with("//") {
        return false;
    }
    let Some((word, words)) = command_word(line) else {
        return false;
    };
    // As `typed`: one of a1pa's commands reads one line of words, and one that takes none runs
    // alone; else a template of that name.
    Cmd::named(word).is_some_and(|cmd| words.is_empty() || cmd.takes_words())
        || templates.iter().any(|t| t.name.eq_ignore_ascii_case(word))
        || cli.runs(line)
}

/// What the registry knows for one conversation, owned: what a reply asks once its commands are
/// read, apart from the lists it was made of (held by the view in an `Rc`, never copied).
#[derive(Debug, Default)]
pub struct Known {
    templates: Vec<Template>,
    cli: Vec<OfferedCommand>,
    smart: bool,
}

impl Known {
    /// The templates read for the conversation and its CLI's commands.
    pub fn new(templates: &[Template], cli: Cli) -> Known {
        Known {
            // Copied: the reply asks after the lists it was read from are gone (a few short
            // entries, once per change of what the conversation offers).
            templates: templates.to_vec(),
            cli: cli.commands.to_vec(),
            smart: cli.smart,
        }
    }

    /// Whether `line` runs as a command (`known`).
    pub fn knows(&self, line: &str) -> bool {
        // Its name is the CLI's own word in the list, never asked here.
        let cli = Cli {
            name: "",
            commands: &self.cli,
            smart: self.smart,
        };
        known(line, &self.templates, cli)
    }

    /// Whether it was made of `templates` and `cli` (compared, never copied): a view need not
    /// tell its replies again.
    pub fn is(&self, templates: &[Template], cli: Cli) -> bool {
        self.templates == templates && self.cli == cli.commands && self.smart == cli.smart
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(name: &str) -> Template {
        Template {
            name: name.into(),
            about: String::new(),
            model: None,
            body: "Review $ARGUMENTS".into(),
        }
    }

    /// a1pa's commands in either language and the user's templates are known; the CLI's only
    /// where it offers them; a path, a doubled slash, a word nobody knows, several lines are not.
    #[test]
    fn a_reply_offers_only_the_commands_the_registry_runs() {
        let templates = [template("triage")];
        let none = Cli::NONE;
        assert!(known("/model", &templates, none));
        assert!(known("/modele", &templates, none));
        assert!(known("/triage 12", &templates, none));
        assert!(!known("/review", &templates, none));
        let review = [OfferedCommand {
            name: "code-review".into(),
            aliases: vec!["review".into()],
            ..Default::default()
        }];
        let cli = Cli {
            name: "Claude Code",
            commands: &review,
            smart: false,
        };
        assert!(known("/review 42", &templates, cli));
        assert!(Known::new(&templates, cli).knows("/code-review"));
        for line in ["/usr/bin", "//model", "/", "/zzz", "/model\nmore", "model"] {
            assert!(!known(line, &templates, cli), "{line:?}");
        }
        // A command that takes no words, written with some, is words.
        assert!(!known("/stop now", &templates, none));
    }
}
