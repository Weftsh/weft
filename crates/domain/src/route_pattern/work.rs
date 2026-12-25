//! How much work it is to compile a route, worked out before it is done: whoever compiles for anyone who asks
//! (weft.sh's vercel.json checker) stops at a limit. It is counted on the tree the compiler itself reads, never on the
//! pattern's text, and it is the same on every machine.

use fancy_regex::{AstNode, Expr, LookAround};

use super::PathPattern;
use crate::Conditions;
use crate::condition_check::expression;

/// A class by name that is small (`\d`, `\s`).
const NAMED: usize = 30;
/// A letter's class (`\w`, `\p{L}`), or one written out that holds one.
const LETTERS: usize = 300;
/// A class read in any case that may hold most characters: each of them is looked up.
const ANY_CASE: usize = 5_000;

/// The work of compiling a route's `source` and conditions, one for about a microsecond of a release build, and rather
/// too much than too little.
pub fn route_work(source: &str, when: &Conditions) -> usize {
    let values = when.has.iter().chain(&when.missing).filter_map(|condition| condition.value.as_deref());
    let source = PathPattern::expression(source).map_or(source.len(), |(body, _)| pattern_work(&body));
    values.map(|value| pattern_work(&expression(value))).fold(source, usize::saturating_add)
}

/// The work of one regular expression. One that cannot be read is refused as soon as it is parsed.
fn pattern_work(pattern: &str) -> usize {
    let Ok(tree) = Expr::parse_tree(pattern) else { return pattern.len() };
    // What a group holds is written out again at each reference to it, and a group may hold references itself.
    let (mut total, mut written) = (pattern.len().saturating_add(20), 1_usize);
    let mut left = vec![(&tree.expr, 1_usize)];
    while let Some((expr, times)) = left.pop() {
        total = total.saturating_add(own_work(expr).saturating_mul(times));
        if matches!(expr, Expr::Backref { .. } | Expr::AstNode(AstNode::Backref { .. }, _)) {
            written = written.saturating_mul(times.saturating_add(1));
        }
        let times = times.saturating_mul(copies(expr));
        left.extend(expr.children_iter().map(|child| (child, times)));
    }
    total.saturating_mul(written)
}

/// How often what `expr` holds is compiled.
fn copies(expr: &Expr) -> usize {
    match expr {
        Expr::Repeat { lo, hi, .. } => (*lo).max(if *hi == usize::MAX { 1 } else { *hi }).max(1),
        // Once to look for it backwards and once to check it, at every depth.
        Expr::LookAround(_, LookAround::LookBehind | LookAround::LookBehindNeg) => 3,
        _ => 1,
    }
}

/// The work of `expr` without what it holds.
fn own_work(expr: &Expr) -> usize {
    match expr {
        Expr::Literal { val, .. } => val.len().saturating_add(1),
        Expr::Delegate { inner, casei } => class_work(inner, *casei),
        Expr::LookAround(..) | Expr::AtomicGroup(_) => 30,
        Expr::Any { .. } | Expr::Repeat { .. } | Expr::GeneralNewline { .. } | Expr::Backref { .. } => 5,
        _ => 2,
    }
}

/// The work of a class: `\w`, or `[...]` with what is in it.
fn class_work(class: &str, any_case: bool) -> usize {
    let (mut wide, mut ranges, mut sets, mut before) = (false, false, 0_usize, None);
    let mut once = class.len().saturating_add(10);
    for c in class.chars() {
        match (before, c) {
            // `\d`, `\s` and what stands for one character are small; `\D`, `\S` and any other letter may not be.
            (Some('\\'), c) if c.is_ascii_alphabetic() => {
                once = once.saturating_add(NAMED);
                wide |= !"dstnrfv".contains(c);
            }
            (Some('\\'), _) => {}
            // A class in a class that is all but what it names. The outermost is turned round after it is read.
            (Some('['), '^') if sets > 1 => wide = true,
            (Some(':'), '^') => wide = true,
            (_, '[' | '&' | '~') => sets += 1,
            (_, '-') => ranges = true,
            _ => wide |= ranges && !c.is_ascii(),
        }
        before = if before == Some('\\') { None } else { Some(c) };
    }
    match (wide, any_case) {
        (false, _) => once,
        (true, false) => once.saturating_add(LETTERS),
        (true, true) => once.saturating_add(ANY_CASE.saturating_mul(sets.max(1))),
    }
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
