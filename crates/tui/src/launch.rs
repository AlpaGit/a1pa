//! The terminal's launch options: its layout (`--inline`, `--full-screen`) and where it opens
//! (`--continue`: the conversation used last; `--conversation <id>`: that one), read before
//! anything starts. A wrong option says so and ends.

/// Where the terminal opens, as its launch options ask.
#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    /// The conversation used last (`--continue`).
    Last,
    /// The conversation of this id (`--conversation <id>`), as the line said on quitting gives it.
    Id(String),
}

/// What the launch options ask for this run.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// The layout (None: as the settings say).
    pub layout: Option<bool>,
    /// Where it opens (None: as it always does).
    pub start: Option<Start>,
}

/// What the launch options ask, or what to say for one this version does not know (with how to
/// use it). `--help` never comes here: the command line says the whole help.
pub fn options(args: impl Iterator<Item = String>) -> Result<Launch, String> {
    let mut launch = Launch::default();
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--inline" | "-i" => launch.layout = Some(true),
            "--full-screen" | "--fullscreen" => launch.layout = Some(false),
            "--continue" | "-c" => launch.start = Some(Start::Last),
            // An id is hex (`new_id`): an option in its place is no id.
            "--conversation" => match args
                .next()
                .filter(|id| !id.trim().is_empty() && !id.starts_with('-'))
            {
                // Owned: the id, kept until the list holds it.
                Some(id) => launch.start = Some(Start::Id(id.trim().to_string())),
                None => return Err(said(crate::texts::option_needs_id(), &arg)),
            },
            other => match other.strip_prefix("--conversation=") {
                Some(id) if !id.trim().is_empty() => {
                    // Owned: the id, kept until the list holds it.
                    launch.start = Some(Start::Id(id.trim().to_string()));
                }
                Some(_) => return Err(said(crate::texts::option_needs_id(), "--conversation")),
                None => return Err(said(crate::texts::unknown_option(), other)),
            },
        }
    }
    Ok(launch)
}

/// What is said for an option this version does not know, or one that lacks its value
/// (`words`, with `{arg}`), then how to use them.
fn said(words: &str, arg: &str) -> String {
    // Owned: the lines said once, before anything starts.
    let said = words.replace("{arg}", arg);
    format!("{said}\n{}", crate::texts::usage_line())
}

#[cfg(test)]
mod tests {
    use super::{Launch, Start, options};

    fn read(args: &[&str]) -> Result<Launch, String> {
        options(args.iter().map(|a| a.to_string()))
    }

    /// `--continue` opens the conversation used last, `--conversation` the one named, with or
    /// without `=`, beside the layout.
    #[test]
    fn the_options_say_where_the_terminal_opens() {
        assert_eq!(read(&[]), Ok(Launch::default()));
        assert_eq!(
            read(&["--continue", "--inline"]),
            Ok(Launch {
                layout: Some(true),
                start: Some(Start::Last)
            })
        );
        let named = Ok(Launch {
            layout: None,
            start: Some(Start::Id("k3x9".into())),
        });
        assert_eq!(read(&["--conversation", "k3x9"]), named);
        assert_eq!(read(&["--conversation=k3x9"]), named);
        // An id missing, or an option unknown: said, with how to use them.
        for wrong in [
            &["--conversation"][..],
            &["--conversation="],
            &["--conversation", "--inline"],
            &["--resume"],
        ] {
            let said = read(wrong).unwrap_err();
            assert!(said.contains("a1pa-tui"), "{said}");
        }
    }
}
