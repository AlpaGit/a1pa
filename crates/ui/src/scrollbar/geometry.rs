//! Where a scrollbar's thumb lies and what the pointer does with it. Pure: plain numbers, the
//! track in logical pixels, the content in the area's own units (pixels, or a conversation's
//! messages).

use crate::theme::size;

/// The thumb's shortest length: a target the pointer still takes on a very long content
/// (AGENTS.md §4).
pub(crate) fn min_thumb() -> f32 {
    f32::from(size::HIT_MIN)
}
/// What a press in the gutter moves: most of the view, a few lines of it kept in sight.
pub(crate) const PAGE: f32 = 0.875;

/// Where an area stands, in its own units: all of its content, the part in view, and how far
/// the view is from the content's start. Copied: three numbers, read at each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Span {
    pub content: f32,
    pub viewport: f32,
    pub offset: f32,
}

impl Span {
    /// How far the view can go from the start.
    pub(crate) fn room(self) -> f32 {
        (self.content - self.viewport).max(0.)
    }
}

/// The thumb along the track: its start from the track's top, and its length. Copied: two
/// numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Thumb {
    pub(crate) start: f32,
    pub(crate) len: f32,
}

/// The thumb for `span` on a track `track` long; None when everything is in view.
pub(crate) fn thumb(span: Span, track: f32) -> Option<Thumb> {
    // Half a unit of room is none: a list a pixel too tall shows no bar.
    if track <= 0. || span.content <= 0. || span.room() < 0.5 {
        return None;
    }
    let len = (track * span.viewport / span.content).clamp(min_thumb().min(track), track);
    let start = (track - len) * (span.offset / span.room()).clamp(0., 1.);
    Some(Thumb { start, len })
}

/// The view's offset that puts the thumb's start at `start` (the thumb dragged there).
pub(crate) fn offset_at(span: Span, track: f32, len: f32, start: f32) -> f32 {
    let free = track - len;
    if free <= 0. {
        return 0.;
    }
    (start / free).clamp(0., 1.) * span.room()
}

/// What lies under the pointer `y` along the track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The gutter above the thumb: a press there pages toward the start.
    Before,
    Thumb,
    /// The gutter under it: toward the end.
    After,
}

pub(crate) fn part(thumb: Thumb, y: f32) -> Part {
    if y < thumb.start {
        Part::Before
    } else if y >= thumb.start + thumb.len {
        Part::After
    } else {
        Part::Thumb
    }
}

/// The offset a page from `span` reaches, toward the end (`after`) or the start.
pub(crate) fn paged(span: Span, after: bool) -> f32 {
    let step = span.viewport * PAGE;
    let to = if after {
        span.offset + step
    } else {
        span.offset - step
    };
    to.clamp(0., span.room())
}

/// A press held in the gutter pages on while the thumb has not reached the pointer: true while
/// the pointer is still on the side it pages toward.
pub(crate) fn pages_on(thumb: Thumb, y: f32, after: bool) -> bool {
    match part(thumb, y) {
        Part::After => after,
        Part::Before => !after,
        Part::Thumb => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: f32 = 400.;

    #[test]
    fn the_thumb_shows_the_part_in_view_where_it_is() {
        // Everything in view: no bar.
        let all = Span {
            content: 300.,
            viewport: 400.,
            offset: 0.,
        };
        assert_eq!(thumb(all, TRACK), None);
        // Twice the view: half the track, at its top, its middle, its end.
        let mut span = Span {
            content: 800.,
            viewport: 400.,
            offset: 0.,
        };
        assert_eq!(
            thumb(span, TRACK),
            Some(Thumb {
                start: 0.,
                len: 200.
            })
        );
        span.offset = 200.;
        assert_eq!(thumb(span, TRACK).map(|t| t.start), Some(100.));
        span.offset = 400.;
        assert_eq!(thumb(span, TRACK).map(|t| t.start), Some(200.));
        // A very long content keeps a thumb the pointer can take, and its end still reaches the
        // track's end.
        span = Span {
            content: 1_000_000.,
            viewport: 400.,
            offset: 999_600.,
        };
        let t = thumb(span, TRACK).unwrap();
        assert_eq!(t.len, min_thumb());
        assert_eq!(t.start + t.len, TRACK);
    }

    #[test]
    fn dragging_the_thumb_moves_the_view_in_step_with_it() {
        let span = Span {
            content: 2_000.,
            viewport: 400.,
            offset: 0.,
        };
        let t = thumb(span, TRACK).unwrap();
        // The thumb's start at the middle of its free room: the view at the middle of its own.
        let free = TRACK - t.len;
        assert_eq!(offset_at(span, TRACK, t.len, free / 2.), span.room() / 2.);
        // Past either end: held at the end.
        assert_eq!(offset_at(span, TRACK, t.len, -50.), 0.);
        assert_eq!(offset_at(span, TRACK, t.len, TRACK), span.room());
        // Round trip: where the thumb is put, the next frame draws it.
        let moved = Span {
            offset: offset_at(span, TRACK, t.len, 123.),
            ..span
        };
        assert!((thumb(moved, TRACK).unwrap().start - 123.).abs() < 1e-3);
    }

    #[test]
    fn a_press_in_the_gutter_pages_toward_it_until_the_thumb_reaches_it() {
        let span = Span {
            content: 4_000.,
            viewport: 400.,
            offset: 1_000.,
        };
        let t = thumb(span, TRACK).unwrap();
        assert_eq!(part(t, t.start - 1.), Part::Before);
        assert_eq!(part(t, t.start + 1.), Part::Thumb);
        assert_eq!(part(t, t.start + t.len + 1.), Part::After);
        // A page is most of the view, never past either end.
        assert_eq!(paged(span, true), 1_350.);
        assert_eq!(paged(span, false), 650.);
        let near_end = Span {
            offset: 3_500.,
            ..span
        };
        assert_eq!(paged(near_end, true), near_end.room());
        // Held: it pages on while the pointer is still past the thumb, and stops on it.
        assert!(pages_on(t, TRACK, true));
        assert!(!pages_on(t, t.start + 1., true));
        assert!(!pages_on(t, TRACK, false));
    }
}
