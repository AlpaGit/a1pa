//! The agents' shell dialog: Bash and PowerShell, the one in use marked `*`, each with what it
//! is; under them, Git Bash while it is not on the machine (a1pa installing its copy, a try
//! that failed), and what Codex does.

use alpaa_engine::config::AgentShell;
use alpaa_engine::shell::said;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, CHOICES, Shells};
use crate::port::Port;
use crate::{theme, wrap};

const WIDTH: u16 = 76;

pub fn shells<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, s: &Shells) -> Shown {
    let current = app.port.agent_shell();
    let cw = content_width(area, WIDTH);
    // The lines under the choices, cut to the dialog's width: they set its height. Allocated
    // for this drawing, as every dialog's lines are.
    let mut notes: Vec<Line<'static>> = Vec::new();
    for text in said::bash_line(current, &app.git_bash)
        .into_iter()
        .chain([said::agent_shell_codex().into()])
    {
        notes.push(Line::raw(""));
        notes.extend(wrap::wrap_plain(&text, theme::faint(), cw, &[], &[]));
    }
    let room = dialog(
        f,
        area,
        WIDTH,
        CHOICES.len() + notes.len(),
        said::agent_shell(),
    );
    let w = room.area.width as usize;
    let name = |shell: AgentShell| match shell {
        AgentShell::Bash => "Bash",
        AgentShell::PowerShell => "PowerShell",
    };
    let detail = |shell: AgentShell| match shell {
        AgentShell::Bash => said::bash_detail(),
        AgentShell::PowerShell => said::powershell_detail(),
    };
    let name_w = CHOICES
        .iter()
        .map(|c| wrap::width(name(*c)))
        .max()
        .unwrap_or(0);
    let mut lines: Vec<Line<'static>> = CHOICES
        .iter()
        .enumerate()
        .map(|(k, choice)| {
            let mark = if *choice == current { "* " } else { "  " };
            let label = name(*choice);
            let pad = name_w.saturating_sub(wrap::width(label)) + 3;
            let detail = wrap::truncate(detail(*choice), w.saturating_sub(2 + name_w + 3));
            let mark_style = if k == s.sel {
                theme::text()
            } else {
                theme::accent()
            };
            let line = Line::from(vec![
                Span::styled(mark, mark_style),
                Span::styled(label, theme::text()),
                Span::raw(" ".repeat(pad)),
                Span::styled(detail, theme::faint()),
            ]);
            if k == s.sel {
                highlighted(line, w)
            } else {
                line
            }
        })
        .collect();
    lines.extend(notes);
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    let rows = (0..CHOICES.len().min(room.area.height as usize))
        .map(|k| (room.area.y + k as u16, k))
        .collect();
    (room.rect, rows)
}
