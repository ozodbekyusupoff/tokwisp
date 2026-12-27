use crate::Delta;
use similar::{ChangeTag, TextDiff};
use tokwisp_tokens::estimate;

/// A diff has to be this much smaller than the file, as a share of its tokens.
const WORTH_IT: f64 = 0.6;
/// shortcut: with more lines than this between the first and the last change the file is sent whole,
/// because the diff time grows with the square of it.
const MAX_LINES: usize = 20_000;

pub fn delta(old: &str, new: &str) -> Delta {
    if old == new {
        return Delta::Unchanged;
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    if a.len() + b.len() - 2 * (head + tail) > MAX_LINES {
        return Delta::Full;
    }
    let diff = TextDiff::from_lines(old, new);
    let hunks = diff.unified_diff().context_radius(2).to_string();
    if estimate(&hunks) as f64 > WORTH_IT * estimate(new) as f64 {
        return Delta::Full;
    }
    let count = |tag| diff.iter_all_changes().filter(|c| c.tag() == tag).count();
    Delta::Changed {
        added: count(ChangeTag::Insert),
        removed: count(ChangeTag::Delete),
        hunks,
    }
}
