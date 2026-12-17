//! The terminal's loop once it is taken: it draws, then waits for what comes (keys, the engine, a
//! timer), switches between its own screen and the scrollback, and lends the terminal to the
//! user's editor, until the user quits.

use std::io;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use alpaa_engine::connect;
use alpaa_engine::host::{Front, LinkState};
use alpaa_engine::palette::Signature;

use crate::app::App;
use crate::inline::Inline;
use crate::look::{self, Setup};
use crate::own_editor::{self, Ask};
use crate::port::{FrontPort, Msg};
use crate::{term, theme, view};

/// Where the terminal draws: on a screen of its own, or in its own scrollback.
enum Screen {
    Full(term::Term),
    /// Boxed: its off-screen foot is larger than the full screen's terminal; made once per
    /// switch.
    Inline(Box<Inline>),
}

/// Draws, then waits for what comes (keys, the engine, a timer), until the user quits. `fixed`:
/// a development switch fixes the theme; `data`: the data folder.
pub fn run(
    terminal: term::Term,
    app: &mut App<FrontPort>,
    rx: &Receiver<Msg>,
    tx: &Sender<Msg>,
    front: &Front,
    (fixed, data): (bool, &Path),
) -> io::Result<()> {
    let mut screen = match app.layout.inline() {
        true => Screen::Inline(Box::default()),
        false => Screen::Full(terminal),
    };
    let result = draw_loop(&mut screen, app, rx, tx, front, (fixed, data));
    // In the terminal's own scrollback, the foot goes: the shell's prompt follows the thread.
    if let Screen::Inline(inline) = &mut screen {
        let _ = inline.clear(&mut io::stdout());
    }
    result
}

fn draw_loop(
    screen: &mut Screen,
    app: &mut App<FrontPort>,
    rx: &Receiver<Msg>,
    tx: &Sender<Msg>,
    front: &Front,
    (fixed, data): (bool, &Path),
) -> io::Result<()> {
    let mut cache = view::Cache::default();
    let mut shown = None;
    // The tab: its title, its progress and notifications where the terminal shows them.
    let env = |k: &str| std::env::var(k).ok();
    let mut tab = crate::tab::Tab::new(
        crate::tab::draws_progress(env),
        crate::tab::shows_notifications(env),
    );
    app.term_calls = tab.calls();
    // The terminal said its size changed since the last frame (inline: its lines may have been
    // cut anew).
    let mut resized = false;
    // Until the first screen is drawn: a run on trial then has shown itself.
    let mut first = true;
    // What came while the terminal was taken: the system's appearance, read meanwhile, is in
    // the first frame; the rest is taken once it is drawn.
    let mut early = Vec::new();
    while let Ok(msg) = rx.try_recv() {
        match msg {
            Msg::SystemDark(_) | Msg::Colors(_) => app.handle(msg),
            other => early.push(other),
        }
    }
    loop {
        // What the colors' settings, or the terminal back in focus, ask: its colors (the
        // answer comes as keys, then as `Msg::Colors`), the system's appearance.
        let asks = std::mem::take(&mut app.asks);
        if !fixed && asks.colors {
            term::ask_again(&mut io::stdout());
        }
        if !fixed && asks.system {
            look::ask_system(tx.clone());
        }
        // The colors the settings ask for (the window may have changed dark and light, or the
        // signature color).
        let look = (app.look, app.signature.clone(), app.setup);
        if !fixed && shown.as_ref() != Some(&look) {
            restyle(look.0, &look.1, &look.2);
            shown = Some(look);
        }
        // The layout the settings or the palette ask for: the terminal switches on the spot.
        switch_screen(screen, app, &mut cache)?;
        match screen {
            Screen::Full(terminal) => {
                terminal.draw(|f| view::render(f, app, &mut cache))?;
            }
            Screen::Inline(inline) => {
                let size = crossterm::terminal::size()?;
                inline.draw(&mut io::stdout(), app, &mut cache, size, resized)?;
                resized = false;
            }
        }
        // The tab: the conversation shown, a turn at work or waiting for the user; a moment
        // that calls the user back while the terminal is not in focus.
        tab.frame(app, Instant::now());
        // What was just copied (a selection let go, the last reply): the system's clipboard, and
        // the terminal's own.
        if let Some(text) = app.take_copied(Instant::now()) {
            term::copy(&mut io::stdout(), &text);
            // Drawn again at once: the status line says it was copied.
            continue;
        }
        if std::mem::take(&mut first) {
            // A real screen drawn: a run on trial passes a few seconds later (`versions`).
            alpaa_engine::versions::started();
        }
        // What the user asked of their editor: the terminal is lent to it while it is open.
        if let Some(ask) = app.outside.take() {
            // What was typed reaches the engine first: nothing is lost should the terminal go.
            app.save_drafts();
            let (id, back, taken) = match ask {
                Ask::Edit(id) => {
                    let text = app.draft_of(&id);
                    let inline = match screen {
                        Screen::Inline(inline) => {
                            let _ = inline.clear(&mut io::stdout());
                            true
                        }
                        Screen::Full(_) => false,
                    };
                    let (back, mut taken) = own_editor::run(data, &id, &text, inline);
                    // Drawn anew: the screen was the editor's.
                    if let (Ok(()), Screen::Full(terminal)) = (&taken, &mut *screen) {
                        taken = terminal.clear();
                    }
                    (id, back, taken)
                }
                Ask::Take(id, at) => {
                    let text = app.draft_of(&id);
                    (id, own_editor::take(&at, &text), Ok(()))
                }
            };
            app.wrote_outside(id, back);
            app.save_drafts();
            taken?;
            // Lent meanwhile: everything told to the tab again.
            tab.forget();
            continue;
        }
        for msg in early.drain(..) {
            resized |= take(app, msg, front);
        }
        // A progress shown is told again before the terminal drops it.
        let now = Instant::now();
        let wait = app
            .next_tick(now)
            .min(tab.refresh_in(now).unwrap_or(Duration::MAX))
            .min(cache.next_frame().unwrap_or(Duration::MAX));
        match rx.recv_timeout(wait) {
            Ok(msg) => resized |= take(app, msg, front),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        // What already came is taken before drawing again: a burst is one frame.
        while !app.quit
            && let Ok(msg) = rx.try_recv()
        {
            resized |= take(app, msg, front);
        }
        app.tick(Instant::now());
        if app.quit {
            return Ok(());
        }
    }
}

/// Puts the terminal in the layout asked (`inline`), if it is not in it: the foot taken off for
/// the full screen, the alternate screen left for the scrollback (where the thread is written
/// again).
fn switch_screen(
    screen: &mut Screen,
    app: &mut App<FrontPort>,
    cache: &mut view::Cache,
) -> io::Result<()> {
    let inline = app.layout.inline();
    match screen {
        Screen::Inline(now) if !inline => {
            now.clear(&mut io::stdout())?;
            match term::to_full() {
                Ok(full) => {
                    *screen = Screen::Full(full);
                    *cache = view::Cache::default();
                }
                // No screen of its own to be had: the terminal stays in its scrollback, as it
                // was (the foot drawn again at the next frame), and stops asking.
                Err(e) => {
                    tracing::warn!("the full screen could not be taken: {e}");
                    app.layout.launched = Some(true);
                    **now = Inline::new();
                }
            }
        }
        Screen::Full(_) if inline => {
            term::to_inline();
            *screen = Screen::Inline(Box::default());
            *cache = view::Cache::default();
        }
        _ => {}
    }
    Ok(())
}

/// Takes what came; answers whether the terminal said it changed size.
fn take(app: &mut App<FrontPort>, msg: Msg, front: &Front) -> bool {
    // Hosting from now on (at start, or a host gone): the checks are this process's.
    let hosting = matches!(msg, Msg::Link(LinkState::Hosting));
    let resized = matches!(msg, Msg::Term(crossterm::event::Event::Resize(..)));
    app.handle(msg);
    if hosting {
        checks(front);
    }
    resized
}

/// While this process runs the engine, once the screen is up (its link comes after the first
/// drawing): the accounts' sign-in and plan windows (a CLI each, never a model call), the API
/// keys' model lists (a light request each), a1pa's own Git Bash where the agents need one, and
/// the calls' scratch folders that ended processes left, as the window does.
fn checks(front: &Front) {
    if let Some(engine) = front.engine() {
        engine.read_plans(connect::plan_reader());
        // An API key's models, as its provider lists them (no model call, nothing billed).
        engine.read_models(alpaa_engine::key_models::reader());
        // A ChatGPT account's banked resets, spent on the user's gesture alone (Usage).
        engine.spend_resets(connect::reset_spender());
        // A ChatGPT account's images, made by its Codex when an agent asks for one.
        engine.make_images(connect::image_maker());
        // The trash's upkeep, which erases the sessions of what it deletes for good.
        engine.erase_sessions(connect::session_eraser());
        engine.check_accounts();
        engine.keep_git_bash();
        engine.keep_updated();
        // The scratch folders of a1pa's calls that ended processes left behind, away.
        engine.tidy_scratch();
    }
}

/// Draws with the theme the settings ask for, on what was found of the terminal and the system,
/// with their signature color.
pub fn restyle(look: look::Look, signature: &Signature, setup: &Setup) {
    theme::set(theme::choose(look, setup).signed(signature));
}
