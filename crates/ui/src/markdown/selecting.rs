//! A reply's selection, from the pointer: the press, the drag that follows it wherever the
//! pointer goes, the release; a press elsewhere clears it. Once let go, a small "Quote" offer
//! floats under its end (the keys and the context menu do the same, AGENTS.md §3.8).

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, HitboxBehavior, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Styled, Window,
    anchored, canvas, deferred, div, point,
};

use super::Markdown;
use super::select::{self, Pieces, QuoteSelection, Selection, Spot, Unit};
use crate::components::button::Button;
use crate::components::pointer_menu::{Pointed, context_menu_open, point_at};
use crate::components::popover::Popover;
use crate::icon::IconName;
use crate::strings::{self, Word};
use crate::theme::space;

impl Markdown {
    /// The text selected here, as copied; None when nothing is.
    pub fn selected_text(&self) -> Option<String> {
        let selection = self.selection.filter(|s| !s.is_empty())?;
        let text = select::copied(self.words.iter(), selection.ordered());
        (!text.is_empty()).then_some(text)
    }

    /// Whether some text is selected here (without making its copy).
    pub fn has_selection(&self) -> bool {
        self.selection.is_some_and(|s| {
            let (start, end) = s.ordered();
            self.words
                .iter()
                .enumerate()
                .any(|(ix, w)| select::range_in(ix, &w.text, (start, end)).is_some())
        })
    }

    /// The offer to quote goes; the selection stays.
    pub fn hide_offer(&mut self, cx: &mut Context<Self>) {
        if self.chip.take().is_some() {
            cx.notify();
        }
    }

    /// Where the selection ends, in the window, under its last line: where a menu opened from
    /// the keyboard shows. None while nothing is selected, or before the reply is drawn.
    pub fn selection_end(&self) -> Option<Point<Pixels>> {
        let origin = self.drawn.get()?.origin;
        self.end.map(|at| point(origin.x + at.x, origin.y + at.y))
    }

    /// Nothing is selected here any more.
    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.selection.take().is_some() {
            self.chip = None;
            self.end = None;
            cx.notify();
        }
    }

    /// A press at `spot`: a new selection there (a word on a double click, the whole piece on a
    /// triple click), or, with Shift, the one here extended to it.
    fn press(
        &mut self,
        pieces: &Pieces,
        spot: Spot,
        clicks: usize,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        let len = pieces.len_of(spot.piece);
        self.selection = Some(match (clicks, self.selection) {
            (0 | 1, Some(held)) if shift => Selection {
                head: spot,
                dragging: Some(Unit::Chars),
                ..held
            },
            (0 | 1, _) => Selection {
                anchor: spot,
                head: spot,
                dragging: Some(Unit::Chars),
            },
            (2, _) => {
                let (start, end) = pieces.word_of(spot);
                Selection {
                    anchor: start,
                    head: end,
                    dragging: Some(Unit::Words(start, end)),
                }
            }
            _ => Selection {
                anchor: Spot::new(spot.piece, 0),
                head: Spot::new(spot.piece, len),
                dragging: Some(Unit::Pieces(spot.piece)),
            },
        });
        self.chip = None;
        self.end = None;
        select::hold(cx.weak_entity(), cx);
        cx.notify();
    }

    /// The pointer, its button held, reached `spot`.
    fn drag(&mut self, pieces: &Pieces, spot: Spot, cx: &mut Context<Self>) {
        let Some(held) = self.selection.filter(|s| s.dragging.is_some()) else {
            return;
        };
        let moved = select::dragged(held, spot, |ix| pieces.len_of(ix), |s| pieces.word_of(s));
        if moved != held {
            self.selection = Some(moved);
            cx.notify();
        }
    }

    /// The button let go: the selection stays, and the offer to quote it floats under its end
    /// while the focus stays where it is now.
    fn release(&mut self, pieces: &Pieces, window: &Window, cx: &mut Context<Self>) {
        let Some(held) = self.selection.as_mut().filter(|s| s.dragging.is_some()) else {
            return;
        };
        held.dragging = None;
        select::forget_drag();
        let held = *held;
        // Only words are worth quoting: a run of spaces selected offers nothing.
        let worth = self.selected_text().is_some_and(|t| !t.trim().is_empty());
        self.end = self
            .drawn
            .get()
            .and_then(|d| chip_at(pieces, held.ordered().1, d.origin));
        self.chip = worth
            .then_some(self.end)
            .flatten()
            // A handle to the focus it is offered under, kept to compare (shared, not copied).
            .map(|at| (at, window.focused(cx)));
        cx.notify();
    }

    /// The reply drawn with what its selection needs: the press and the right press on it, the
    /// listeners of the drag and of a press elsewhere, the offer to quote.
    pub(super) fn selectable(
        &self,
        document: Div,
        pieces: Pieces,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let entity = cx.weak_entity();
        let held = self.selection.is_some_and(|s| !s.is_empty());
        // Shared by the listeners of this frame: the pieces they read, the reply they act on.
        let (press_pieces, press_on) = (pieces.clone(), entity.clone());
        let (right_pieces, right_on) = (pieces.clone(), entity.clone());
        // Shared with the canvas, which tells where the reply was painted.
        let drawn = Rc::clone(&self.drawn);
        // A handle to the focus now (shared), compared with the one the offer was made under.
        let focused = window.focused(cx);
        let chip = self
            .chip
            .as_ref()
            .filter(|(_, under)| held && !context_menu_open() && *under == focused)
            .map(|(at, _)| quote_chip(*at, window));
        document
            .relative()
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                let Some(spot) = select::spot_at(&press_pieces, event.position) else {
                    return;
                };
                let (clicks, shift) = (event.click_count, event.modifiers.shift);
                press_on
                    .update(cx, |md, cx| {
                        md.press(&press_pieces, spot, clicks, shift, cx)
                    })
                    .ok();
            })
            // A right press on the selection: the menu of what holds the reply offers it first.
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                let Some(md) = right_on.upgrade() else { return };
                let md = md.read(cx);
                let on = select::spot_at(&right_pieces, event.position)
                    .is_some_and(|spot| md.selection.is_some_and(|s| s.holds(spot)));
                if on && let Some(text) = md.selected_text() {
                    point_at(event.position, Pointed::Selection(text.into()));
                }
            })
            .child(
                canvas(
                    move |bounds, window, _| {
                        drawn.set(Some(bounds));
                        window.insert_hitbox(bounds, HitboxBehavior::Normal)
                    },
                    move |_, hitbox, window, cx| listen(entity, pieces, hitbox, held, window, cx),
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .children(chip)
    }
}

/// The listeners of a drag (it goes on wherever the pointer is, in the window) and of a press
/// elsewhere, which clears the selection: registered as the reply is painted, for that frame.
fn listen(
    entity: gpui::WeakEntity<Markdown>,
    pieces: Pieces,
    hitbox: gpui::Hitbox,
    held: bool,
    window: &mut Window,
    cx: &App,
) {
    if dragging(&entity, cx) {
        select::note_drag(&entity, &pieces);
    }
    // Shared by the drag's two listeners and the press elsewhere's.
    let (moved, moved_on) = (pieces.clone(), entity.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != gpui::DispatchPhase::Bubble || !dragging(&moved_on, cx) {
            return;
        }
        // A release outside the window never reaches here: the next move without the button
        // held ends the drag.
        if event.pressed_button == Some(MouseButton::Left) {
            if let Some(spot) = select::spot_at(&moved, event.position) {
                moved_on.update(cx, |md, cx| md.drag(&moved, spot, cx)).ok();
            }
        } else {
            moved_on
                .update(cx, |md, cx| md.release(&moved, window, cx))
                .ok();
        }
    });
    // A weak handle for the release's listener (the press elsewhere's takes the first).
    let up_on = entity.clone();
    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
        if phase == gpui::DispatchPhase::Bubble && dragging(&up_on, cx) {
            up_on
                .update(cx, |md, cx| md.release(&pieces, window, cx))
                .ok();
        }
    });
    if held {
        // A press elsewhere (the composer, the list, the space between messages) clears it; a
        // press on a context menu, or one that closes it, leaves it.
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == gpui::DispatchPhase::Bubble
                && event.button == MouseButton::Left
                && !hitbox.is_hovered(window)
                && !context_menu_open()
            {
                entity.update(cx, |md, cx| md.clear_selection(cx)).ok();
            }
        });
    }
}

/// The thread moved under a pointer at rest (a drag past its edge): the selection being dragged
/// goes on to what is under the pointer now, as a move there would take it.
pub fn drag_on(position: Point<Pixels>, _: &mut Window, cx: &mut App) {
    let Some((md, pieces)) = select::in_drag() else {
        return;
    };
    if let Some(spot) = select::spot_at(&pieces, position) {
        md.update(cx, |md, cx| md.drag(&pieces, spot, cx)).ok();
    }
}

/// The left button let go anywhere in the window, heard first by its root: the selection being
/// dragged ends there too, its offer to quote shown, even when its reply is no longer drawn (a
/// drag past the thread's edge moved it out of view, its listeners with it).
pub(crate) fn let_go_drag(window: &Window, cx: &mut App) {
    let Some((md, pieces)) = select::take_drag() else {
        return;
    };
    md.update(cx, |md, cx| md.release(&pieces, window, cx)).ok();
}

fn dragging(entity: &gpui::WeakEntity<Markdown>, cx: &App) -> bool {
    entity
        .upgrade()
        .is_some_and(|md| md.read(cx).selection.is_some_and(|s| s.dragging.is_some()))
}

/// Where the offer to quote floats, inside the reply drawn at `origin`: under the line of the
/// selection's `end`, at its place across.
fn chip_at(pieces: &Pieces, end: Spot, origin: Point<Pixels>) -> Option<Point<Pixels>> {
    let layout = pieces.layouts.get(end.piece)?;
    let at = layout
        .position_for_index(end.at.min(pieces.len_of(end.piece)))
        .map(|p| point(p.x, p.y + layout.line_height()))
        .unwrap_or_else(|| layout.bounds().bottom_left());
    Some(point(at.x - origin.x, at.y - origin.y))
}

/// The offer to quote: a small floating button under the selection's end, above what follows
/// the reply, kept inside the window. A press on it stays its own.
fn quote_chip(at: Point<Pixels>, window: &Window) -> AnyElement {
    let keys = window
        .highest_precedence_binding_for_action(&QuoteSelection)
        .map(|binding| {
            // Made when drawn: the keys said in the tooltip (a few characters).
            binding
                .keystrokes()
                .iter()
                .map(|k| k.unparse())
                .collect::<Vec<_>>()
                .join(" ")
        });
    let button = Button::new("md-quote", strings::word(Word::Quote))
        .ghost()
        .small()
        .icon(IconName::TextQuote);
    let button = match keys {
        // Read from the keymap: the user's keys already.
        Some(keys) => button.bound_shortcut(keys),
        None => button,
    };
    div()
        .absolute()
        .left(at.x)
        .top(at.y + space::S1)
        .child(deferred(
            anchored().snap_to_window_with_margin(space::S2).child(
                div()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(Popover::new().child(button.on_click(|_, window, cx| {
                        // Boxed: what a dispatched action is (a unit struct, no allocation).
                        window.dispatch_action(Box::new(QuoteSelection), cx)
                    }))),
            ),
        ))
        .into_any_element()
}
