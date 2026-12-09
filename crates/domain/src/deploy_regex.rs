//! A regular expression a deploy wrote (a route's source, a condition's value), compiled only when it keeps to what
//! route patterns are written in: JavaScript's regular expressions (decision 0049), with look-around,
//! back-references and atomic groups. fancy-regex reads more, from Oniguruma and PCRE: conditionals, subroutine
//! calls and recursion, backtracking verbs, `\K`, `\G` and the absent operator. On some of those it panics as it
//! matches, or takes seconds to compile, beyond the limit a visitor's path is held to (the fuzz targets found
//! both, decision 0117), so a pattern that uses one is refused, as one it cannot read is.

use fancy_regex::{AstNode, Expr, Regex};

/// Why a pattern was not compiled.
#[derive(Debug)]
pub(crate) enum Refused {
    /// fancy-regex could not read it.
    Unreadable(fancy_regex::Error),
    /// It uses this, which JavaScript's regular expressions do not have.
    NotJavaScript(&'static str),
}

impl core::fmt::Display for Refused {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unreadable(error) => error.fmt(f),
            Self::NotJavaScript(what) => {
                write!(f, "it uses {what}, which JavaScript's regular expressions do not have")
            }
        }
    }
}

/// `pattern` compiled, unless it cannot be read or uses what JavaScript's regular expressions do not have.
pub(crate) fn compile(pattern: &str) -> Result<Regex, Refused> {
    let tree = Expr::parse_tree(pattern).map_err(Refused::Unreadable)?;
    if tree.contains_subroutines {
        return Err(Refused::NotJavaScript("a subroutine call"));
    }
    // A list, not recursion: the parser's own limit on nesting is all that bounds the tree.
    let mut left = vec![&tree.expr];
    while let Some(expr) = left.pop() {
        if let Some(what) = not_javascript(expr) {
            return Err(Refused::NotJavaScript(what));
        }
        left.extend(expr.children_iter());
    }
    Regex::new(pattern).map_err(Refused::Unreadable)
}

/// What `expr` itself is, when JavaScript's regular expressions do not have it.
fn not_javascript(expr: &Expr) -> Option<&'static str> {
    match expr {
        Expr::Conditional { .. }
        | Expr::BackrefExistsCondition { .. }
        | Expr::AstNode(AstNode::BackrefExistsCondition { .. }, _) => Some("a conditional"),
        Expr::SubroutineCall(_)
        | Expr::BackrefWithRelativeRecursionLevel { .. }
        | Expr::DefineGroup { .. }
        | Expr::AstNode(AstNode::SubroutineCall(_), _) => Some("a subroutine call"),
        Expr::BacktrackingControlVerb(_) => Some("a backtracking control verb"),
        Expr::Absent(_) => Some("the absent operator"),
        Expr::KeepOut => Some("`\\K`"),
        Expr::ContinueFromPreviousMatchEnd => Some("`\\G`"),
        _ => None,
    }
}

#[cfg(test)]
#[path = "deploy_regex_tests.rs"]
mod tests;
