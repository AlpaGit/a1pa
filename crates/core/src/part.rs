use std::fmt;

/// Node `(l, i)` of the tree: the `2^l` messages from `i × 2^l` on (docs/MEMORY.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Part {
    pub l: u32,
    pub i: u64,
}

impl Part {
    pub const fn new(l: u32, i: u64) -> Part {
        Part { l, i }
    }

    pub const fn leaf(i: u64) -> Part {
        Part { l: 0, i }
    }

    /// How many messages it covers.
    pub const fn n(self) -> u64 {
        1 << self.l
    }

    /// Its first message.
    pub const fn first(self) -> u64 {
        self.i << self.l
    }

    /// Its last message.
    pub const fn last(self) -> u64 {
        ((self.i + 1) << self.l) - 1
    }

    /// `[first, last]`.
    pub const fn span(self) -> (u64, u64) {
        (self.first(), self.last())
    }

    /// Its place in the tree index: in-order, `(2i + 1) × 2^l − 1`.
    pub const fn slot(self) -> u64 {
        ((2 * self.i + 1) << self.l) - 1
    }

    /// The two nodes it merges; none for a message.
    pub fn halves(self) -> Option<[Part; 2]> {
        (self.l > 0).then(|| {
            [
                Part::new(self.l - 1, 2 * self.i),
                Part::new(self.l - 1, 2 * self.i + 1),
            ]
        })
    }

    pub const fn parent(self) -> Part {
        Part {
            l: self.l + 1,
            i: self.i >> 1,
        }
    }

    pub const fn sibling(self) -> Part {
        Part {
            l: self.l,
            i: self.i ^ 1,
        }
    }

    /// Where a compaction's view ends: before the message, or after the merge's last one.
    pub const fn ctx(self) -> u64 {
        if self.l == 0 {
            self.i
        } else {
            (self.i + 1) << self.l
        }
    }

    /// The node `id+n` names, if `n` is a power of two and `id` a multiple of it.
    pub fn named(id: u64, n: u64) -> Option<Part> {
        (n.is_power_of_two() && id.is_multiple_of(n)).then(|| Part::new(n.trailing_zeros(), id / n))
    }

    /// The tree's roots for `count` messages: one per bit of the count, largest first.
    pub fn roots(count: u64) -> Vec<Part> {
        let mut out = Vec::new();
        let mut id = 0u64;
        for l in (0..64u32).rev() {
            let n = 1u64 << l;
            if count - id >= n {
                out.push(Part::new(l, id >> l));
                id += n;
            }
        }
        out
    }
}

/// Its zoom target, `id+n`.
impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}+{}", self.first(), self.n())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_spans() {
        let p = Part::new(3, 5);
        assert_eq!(p.to_string(), "40+8");
        assert_eq!(p.span(), (40, 47));
        assert_eq!(Part::named(40, 8), Some(p));
        assert_eq!(Part::named(41, 8), None);
        assert_eq!(Part::named(40, 6), None);
        assert_eq!(p.halves(), Some([Part::new(2, 10), Part::new(2, 11)]));
        assert_eq!(Part::leaf(7).halves(), None);
    }

    #[test]
    fn slots_are_in_order_and_unique() {
        // In-order layout: leaves at even slots, a parent between its halves.
        assert_eq!(Part::leaf(0).slot(), 0);
        assert_eq!(Part::leaf(1).slot(), 2);
        assert_eq!(Part::new(1, 0).slot(), 1);
        assert_eq!(Part::new(2, 0).slot(), 3);
        let mut seen = std::collections::HashSet::new();
        for l in 0..8 {
            for i in 0..(256 >> l) {
                assert!(seen.insert(Part::new(l, i).slot()));
            }
        }
    }

    #[test]
    fn roots_cover_the_count() {
        assert!(Part::roots(0).is_empty());
        assert_eq!(
            Part::roots(11),
            vec![Part::new(3, 0), Part::new(1, 4), Part::new(0, 10)]
        );
        for count in 0..300u64 {
            let roots = Part::roots(count);
            let mut at = 0;
            for r in &roots {
                assert_eq!(r.first(), at);
                at = r.last() + 1;
            }
            assert_eq!(at, count);
        }
    }

    #[test]
    fn ctx() {
        assert_eq!(Part::leaf(9).ctx(), 9);
        assert_eq!(Part::new(2, 1).ctx(), 8);
    }
}
