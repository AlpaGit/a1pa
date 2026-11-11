//! The agents' shell, on Windows (docs/CONNECTORS.md §6.10), chosen in a dialog as in the
//! window's settings: Bash or PowerShell, then what Git Bash is doing while it is not on the
//! machine, and what Codex does.

use alpaa_engine::config::AgentShell;

/// The choices, in their order on screen.
pub const CHOICES: [AgentShell; 2] = [AgentShell::Bash, AgentShell::PowerShell];

pub struct Shells {
    pub sel: usize,
}

impl Shells {
    /// Opens on the one in use.
    pub fn new(current: AgentShell) -> Shells {
        Shells {
            sel: CHOICES.iter().position(|c| *c == current).unwrap_or(0),
        }
    }

    pub fn step(&mut self, by: isize) {
        self.sel = (self.sel as isize + by).clamp(0, CHOICES.len() as isize - 1) as usize;
    }

    pub fn chosen(&self) -> AgentShell {
        CHOICES[self.sel.min(CHOICES.len() - 1)]
    }
}
