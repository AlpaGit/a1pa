//! What one text added to another, line by line, as a draft merge needs it (`merge_draft`).

use std::collections::HashMap;

/// Lines in `old` and `new` past which a diff counts lines instead of aligning them (a pasted
/// log: the alignment's table would cost its square).
const ALIGN_MAX: usize = 1_000_000;

/// The lines `new` holds that `old` did not, in order, as they are: a closing fence, an "ok"
/// typed again, the blank lines between paragraphs (they are the other's text, even when a line
/// alike is already somewhere else). Lines the two share at their start and end are set aside
/// first; the rest is aligned (longest common lines), or counted when it is too long for that.
pub(super) fn added_lines(old: &str, new: &str) -> String {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let kept: Vec<bool> = if a.len().saturating_mul(b.len()) <= ALIGN_MAX {
        aligned(a, b)
    } else {
        let mut left: HashMap<&str, usize> = HashMap::new();
        for l in a {
            *left.entry(l).or_default() += 1;
        }
        b.iter()
            .map(|l| match left.get_mut(l) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    true
                }
                _ => false,
            })
            .collect()
    };
    let lines: Vec<&str> = b
        .iter()
        .zip(kept)
        .filter_map(|(l, k)| (!k).then_some(*l))
        .collect();
    lines.join("\n").trim_matches('\n').to_string()
}

/// Which lines of `b` belong to a longest run of lines `a` and `b` share, in order.
fn aligned(a: &[&str], b: &[&str]) -> Vec<bool> {
    let (n, m) = (a.len(), b.len());
    // `len[i][j]`: the longest shared run of `a[i..]` and `b[j..]`.
    let mut len = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            len[at(i, j)] = if a[i] == b[j] {
                len[at(i + 1, j + 1)] + 1
            } else {
                len[at(i + 1, j)].max(len[at(i, j + 1)])
            };
        }
    }
    let mut kept = vec![false; m];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            kept[j] = true;
            i += 1;
            j += 1;
        } else if len[at(i + 1, j)] >= len[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    kept
}
