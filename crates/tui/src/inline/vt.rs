//! A small terminal for the tests: it plays what the inline screen tells a terminal (the moves,
//! clears, styles and text `writer` uses), with a scrollback above its screen, so that what a
//! user would see, and scroll back to, can be checked and painted.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use unicode_width::UnicodeWidthStr;

/// A cell: its text and its style.
type Cell = (String, Style);

pub(crate) struct Vt {
    pub w: u16,
    pub h: u16,
    screen: Vec<Vec<Cell>>,
    pub scrollback: Vec<Vec<Cell>>,
    pub x: u16,
    pub y: u16,
    /// The last column was written: the next character goes to the next line.
    wrap: bool,
    style: Style,
    pub cursor_shown: bool,
}

fn blank_row(w: u16) -> Vec<Cell> {
    vec![(" ".to_string(), Style::new()); usize::from(w)]
}

impl Vt {
    pub(crate) fn new(w: u16, h: u16) -> Vt {
        Vt {
            w,
            h,
            screen: (0..h).map(|_| blank_row(w)).collect(),
            scrollback: Vec::new(),
            x: 0,
            y: 0,
            wrap: false,
            style: Style::new(),
            cursor_shown: true,
        }
    }

    /// The screen's rows as text, trailing blanks cut.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.screen.iter().map(|r| text(r)).collect()
    }

    /// Every row the terminal holds: its scrollback, then its screen, as text.
    pub(crate) fn all(&self) -> Vec<String> {
        self.scrollback
            .iter()
            .chain(&self.screen)
            .map(|r| text(r))
            .collect()
    }

    /// The screen as a buffer, to keep as a shot.
    pub(crate) fn buffer(&self) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, self.w, self.h));
        for (y, row) in self.screen.iter().enumerate() {
            for (x, (sym, style)) in row.iter().enumerate() {
                if !sym.is_empty() {
                    buf[(x as u16, y as u16)].set_symbol(sym).set_style(*style);
                }
            }
        }
        buf
    }

    /// A resize: the screen keeps its top rows (no reflow), the cursor stays where it can.
    pub(crate) fn resize(&mut self, w: u16, h: u16) {
        for row in &mut self.screen {
            row.resize(usize::from(w), (" ".to_string(), Style::new()));
        }
        while self.screen.len() > usize::from(h) {
            let top = self.screen.remove(0);
            self.scrollback.push(top);
            self.y = self.y.saturating_sub(1);
        }
        while self.screen.len() < usize::from(h) {
            self.screen.push(blank_row(w));
        }
        self.w = w;
        self.h = h;
        self.x = self.x.min(w - 1);
        self.y = self.y.min(h - 1);
    }

    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        let s = String::from_utf8_lossy(bytes);
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\x1b' => match chars.next() {
                    Some('[') => {
                        let mut params = String::new();
                        let mut fin = ' ';
                        for d in chars.by_ref() {
                            if ('\x40'..='\x7e').contains(&d) {
                                fin = d;
                                break;
                            }
                            params.push(d);
                        }
                        self.csi(&params, fin);
                    }
                    Some(']') => {
                        // An OSC (a link): up to BEL or ST, nothing drawn.
                        while let Some(d) = chars.next() {
                            if d == '\x07' {
                                break;
                            }
                            if d == '\x1b' && chars.peek() == Some(&'\\') {
                                chars.next();
                                break;
                            }
                        }
                    }
                    _ => {}
                },
                '\r' => {
                    self.x = 0;
                    self.wrap = false;
                }
                '\n' => {
                    self.wrap = false;
                    self.down();
                }
                c => self.print(c),
            }
        }
    }

    fn down(&mut self) {
        if self.y + 1 >= self.h {
            let top = self.screen.remove(0);
            self.scrollback.push(top);
            self.screen.push(blank_row(self.w));
        } else {
            self.y += 1;
        }
    }

    fn print(&mut self, c: char) {
        let mut tmp = [0u8; 4];
        let sym = c.encode_utf8(&mut tmp);
        let cw = UnicodeWidthStr::width(&*sym) as u16;
        if cw == 0 {
            // A mark joined to the cell before.
            if self.x > 0 {
                let x = usize::from(self.x - 1);
                self.screen[usize::from(self.y)][x].0.push(c);
            }
            return;
        }
        if self.wrap {
            self.x = 0;
            self.wrap = false;
            self.down();
        }
        let row = &mut self.screen[usize::from(self.y)];
        row[usize::from(self.x)] = (sym.to_string(), self.style);
        for k in 1..cw {
            if let Some(cell) = row.get_mut(usize::from(self.x + k)) {
                *cell = (String::new(), self.style);
            }
        }
        if self.x + cw >= self.w {
            self.x = self.w - 1;
            self.wrap = true;
        } else {
            self.x += cw;
        }
    }

    fn csi(&mut self, params: &str, fin: char) {
        let private = params.starts_with('?');
        let nums: Vec<u16> = params
            .trim_start_matches('?')
            .split(';')
            .map(|p| p.parse().unwrap_or(0))
            .collect();
        let n = |k: usize| nums.get(k).copied().filter(|v| *v > 0).unwrap_or(1);
        self.wrap = false;
        match (private, fin) {
            (true, 'h' | 'l') if nums.first() == Some(&25) => self.cursor_shown = fin == 'h',
            (_, 'A') => self.y = self.y.saturating_sub(n(0)),
            (_, 'B') => self.y = (self.y + n(0)).min(self.h - 1),
            (_, 'G') => self.x = (n(0) - 1).min(self.w - 1),
            (_, 'H') => {
                self.y = (n(0) - 1).min(self.h - 1);
                self.x = (n(1) - 1).min(self.w - 1);
            }
            // Erased with the current background, as terminals do.
            (_, 'J') => {
                let (x, y) = (usize::from(self.x), usize::from(self.y));
                let erased = (" ".to_string(), self.erased());
                for cell in &mut self.screen[y][x..] {
                    *cell = erased.clone();
                }
                for row in &mut self.screen[y + 1..] {
                    row.iter_mut().for_each(|c| *c = erased.clone());
                }
            }
            (_, 'K') => {
                let (x, y) = (usize::from(self.x), usize::from(self.y));
                let erased = (" ".to_string(), self.erased());
                for cell in &mut self.screen[y][x..] {
                    *cell = erased.clone();
                }
            }
            (_, 'm') => self.sgr(&nums),
            _ => {}
        }
    }

    /// What an erased cell takes: the current background.
    fn erased(&self) -> Style {
        match self.style.bg {
            Some(bg) => Style::new().bg(bg),
            None => Style::new(),
        }
    }

    fn sgr(&mut self, nums: &[u16]) {
        let mut k = 0;
        while k < nums.len() {
            match nums[k] {
                0 => self.style = Style::new(),
                1 => self.style = self.style.add_modifier(Modifier::BOLD),
                2 => self.style = self.style.add_modifier(Modifier::DIM),
                3 => self.style = self.style.add_modifier(Modifier::ITALIC),
                4 => self.style = self.style.add_modifier(Modifier::UNDERLINED),
                7 => self.style = self.style.add_modifier(Modifier::REVERSED),
                9 => self.style = self.style.add_modifier(Modifier::CROSSED_OUT),
                39 => self.style.fg = Some(Color::Reset),
                49 => self.style.bg = Some(Color::Reset),
                c @ (38 | 48) => {
                    let color = match nums.get(k + 1) {
                        Some(2) => {
                            let rgb = |i: usize| nums.get(k + i).copied().unwrap_or(0) as u8;
                            let col = Color::Rgb(rgb(2), rgb(3), rgb(4));
                            k += 4;
                            col
                        }
                        Some(5) => {
                            let col = Color::Indexed(nums.get(k + 2).copied().unwrap_or(0) as u8);
                            k += 2;
                            col
                        }
                        _ => Color::Reset,
                    };
                    if c == 38 {
                        self.style.fg = Some(color);
                    } else {
                        self.style.bg = Some(color);
                    }
                }
                c @ 30..=37 => self.style.fg = Some(Color::Indexed((c - 30) as u8)),
                c @ 90..=97 => self.style.fg = Some(Color::Indexed((c - 90 + 8) as u8)),
                c @ 40..=47 => self.style.bg = Some(Color::Indexed((c - 40) as u8)),
                c @ 100..=107 => self.style.bg = Some(Color::Indexed((c - 100 + 8) as u8)),
                _ => {}
            }
            k += 1;
        }
    }
}

fn text(row: &[Cell]) -> String {
    let s: String = row.iter().map(|(t, _)| t.as_str()).collect();
    s.trim_end().to_string()
}
