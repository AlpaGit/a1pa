//! The skills, in a dialog as in the window's settings (`alpaa_engine::skills`): each with its
//! state in the conversation shown and how the user wants it, changed with Enter or the arrows;
//! O shows the folder of the user's own. The list is read on the host when the dialog opens and
//! after each change (`Msg::Skills`), each read numbered so an earlier answer never undoes a
//! mode just chosen.

use alpaa_engine::skills::Mode;
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::overlay::Overlay;
use crate::port::Port;

pub struct SkillsDialog {
    pub sel: usize,
}

impl<P: Port> App<P> {
    pub(super) fn open_skills(&mut self) {
        self.read_skills();
        self.overlay = Some(Overlay::Skills(SkillsDialog { sel: 0 }));
    }

    /// Asks the host for the skills of the conversation shown, under a new number.
    fn read_skills(&mut self) {
        self.skills_asked += 1;
        self.port.read_skills(
            self.current.as_deref().unwrap_or_default(),
            self.skills_asked,
        );
    }

    pub(super) fn skills_key(&mut self, k: KeyEvent, ctrl: bool) {
        let n = self.skills.list.len();
        let Some(Overlay::Skills(d)) = &mut self.overlay else {
            return;
        };
        d.sel = d.sel.min(n.saturating_sub(1));
        let sel = d.sel;
        let by = match k.code {
            KeyCode::Up => {
                d.sel = sel.saturating_sub(1);
                return;
            }
            KeyCode::Down | KeyCode::Tab => {
                d.sel = (sel + 1).min(n.saturating_sub(1));
                return;
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => 1,
            KeyCode::Left => -1,
            KeyCode::Esc => {
                self.overlay = None;
                return;
            }
            KeyCode::Char('o' | 'O') if !ctrl => {
                self.port.open_skills_folder();
                return;
            }
            KeyCode::Char(_) if !ctrl => return self.type_in_composer(k),
            _ => return,
        };
        let Some(skill) = self.skills.list.get_mut(sel) else {
            return;
        };
        // The review's skill and the hard cutover's follow their own settings, not a mode.
        let follows = [
            alpaa_engine::skills::REVIEW,
            alpaa_engine::skills::CUTOVER,
            alpaa_engine::skills::CUTOVER_FEATURE,
        ];
        if !skill.own && follows.contains(&skill.name.as_str()) {
            return;
        }
        let at = Mode::ALL.iter().position(|m| *m == skill.mode).unwrap_or(0) as isize;
        let len = Mode::ALL.len() as isize;
        let mode = Mode::ALL[((at + by) % len + len) as usize % Mode::ALL.len()];
        // Shown at once; the host's word on the state follows.
        skill.mode = mode;
        self.port.set_skill(&skill.name, mode);
        self.read_skills();
    }
}
