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
/// Two wide sets of characters in a class put together.
const PUT_TOGETHER: usize = 60;
/// Each character of a class looked up in any case: a few, letters (`\w`), or every character there is.
const FEW: usize = 5;
const EVERY_LETTER: usize = 1_000;
const EVERY_CHARACTER: usize = 10_000;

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
///
/// Read in any case, a class is looked up character by character, and not once: at each property, at the end of each
/// class in it, and twice at each `&&`, `--` or `~~`. So each character that can be part of one of those counts as a
/// look-up of all the class may hold, and that is every character there is unless it is plain that it holds less. Read
/// as it is written, what such a character begins is only put together with the rest.
fn class_work(class: &str, any_case: bool) -> usize {
    let (mut letters, mut most) = (false, false);
    let (mut named, mut look_ups, mut before) = (0_usize, 0_usize, None);
    for (at, c) in class.char_indices() {
        if before == Some('\\') && c.is_ascii_alphabetic() {
            named = named.saturating_add(NAMED);
            letters |= c == 'w';
            // `\d`, `\s` and what stands for one character are small. Any other letter may be anything.
            most |= !"dstnrfvw".contains(c);
        } else {
            // A `^` turns round the class it begins. The outermost is turned round after it is looked up.
            most |= !c.is_ascii() || (c == '^' && at != 1);
        }
        look_ups = look_ups.saturating_add(usize::from("[\\&-~".contains(c)));
        before = if before == Some('\\') { None } else { Some(c) };
    }
    let once = class.len().saturating_add(10).saturating_add(named);
    let once = if letters || most { once.saturating_add(LETTERS) } else { once };
    let held = match (most, letters) {
        (true, _) if !any_case => PUT_TOGETHER,
        _ if !any_case => 0,
        (true, _) => EVERY_CHARACTER,
        (false, true) => EVERY_LETTER,
        (false, false) => FEW,
    };
    once.saturating_add(held.saturating_mul(look_ups))
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
