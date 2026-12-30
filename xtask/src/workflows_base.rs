//! What a pull request is compared with: the `main` it is merged into, the first parent of the commit that is checked
//! out. The base GitHub's event names often trails it, and what was merged in between then counts as this change's: legs
//! ran, and one was red, for what `main` got from somebody else (#2333).

use super::{ends_yaml_block, key_value, unquote};
use crate::scan::strip_hash_comments;

const WHY: &str = "compares a pull request with `pull_request.base.sha`, which often trails the `main` it is merged into: what others merged in between then counts as this change's. Take the first parent of `HEAD`, as the job `plan` of ci.yml does: `git cat-file -p HEAD | sed -n 's/^parent //p' | sed -n 1p`";

const BASE: &str = "pull_request.base.sha";

/// Each line of an `env:` or a `run:` that takes the base from the event, in whatever spelling GitHub reads. Not a
/// `concurrency` group, which compares nothing.
pub(super) fn problems(text: &str) -> Vec<(usize, String)> {
    let mut open = None;
    // All that is read, in one spelling, and where in it each line starts: an expression may go over several.
    let (mut read, mut starts) = (String::new(), Vec::new());
    for (at, line) in (1..).zip(strip_hash_comments(text).lines()) {
        if open.is_some_and(|key| ends_yaml_block(line, key)) {
            open = None;
        }
        let key = key_value(line.trim()).map(|(key, _)| unquote(key));
        if open.is_none() && key.is_some_and(|key| matches!(key.as_str(), "env" | "run")) {
            open = Some(line.len() - line.trim_start_matches([' ', '-']).len());
        }
        starts.push((read.len(), at));
        read.push_str(&if open.is_some() { one_spelling(line) } else { "\n".to_owned() });
    }
    let line_of = |found: usize| starts.iter().rev().find(|(start, _)| *start <= found).map(|(_, at)| *at);
    read.match_indices(BASE).filter_map(|(found, _)| Some((line_of(found)?, WHY.to_owned()))).collect()
}

/// `Pull_Request[ 'base' ].sha` as `pull_request.base.sha`: GitHub takes a name in either case, and in brackets too.
fn one_spelling(line: &str) -> String {
    let kept = line.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\'' | '"' | ']'));
    kept.map(|c| if c == '[' { '.' } else { c.to_ascii_lowercase() }).collect()
}

#[cfg(test)]
#[path = "workflows_base_tests.rs"]
mod tests;
