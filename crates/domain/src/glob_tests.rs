use std::cell::Cell;

use proptest::prelude::*;

use super::*;

/// The three matchers this one took the place of, as they were: each tries every way a star can end in turn. They say
/// what a pattern means; they are not to be run on anything long.
mod before {
    pub(super) fn labels(pattern: &[&str], host: &[&str]) -> bool {
        match (pattern.split_first(), host.split_first()) {
            (None, None) => true,
            (Some((&"**", rest)), Some(_)) => (1..=host.len()).any(|n| labels(rest, &host[n..])),
            (Some((&"*", rest)), Some((_, h))) => labels(rest, h),
            (Some((label, rest)), Some((name, h))) => label == name && labels(rest, h),
            _ => false,
        }
    }

    pub(super) fn path(pattern: &[u8], text: &[u8]) -> bool {
        match pattern {
            [] => text.is_empty(),
            [b'*', b'*', rest @ ..] => (0..=text.len()).any(|n| path(rest, &text[n..])),
            [b'*', rest @ ..] => {
                let segment = text.iter().position(|&c| c == b'/').unwrap_or(text.len());
                (0..=segment).any(|n| path(rest, &text[n..]))
            }
            [c, rest @ ..] => text.split_first().is_some_and(|(t, more)| t == c && path(rest, more)),
        }
    }

    pub(super) fn branch(pattern: &str, text: &str) -> bool {
        let Some((prefix, rest)) = pattern.split_once('*') else { return pattern == text };
        let Some(text) = text.strip_prefix(prefix) else { return false };
        let (crosses, rest) = rest.strip_prefix('*').map_or((false, rest), |r| (true, r));
        text.char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(text.len()))
            .take_while(|&i| crosses || !text[..i].contains('/'))
            .any(|i| branch(rest, &text[i..]))
    }
}

proptest! {
    #[test]
    fn answers_as_the_three_matchers_before_it_did(pattern in "[ab/é*]{0,7}", text in "[ab/é]{0,9}") {
        let now = glob_matches(&pattern, &text);
        prop_assert_eq!(now, before::path(pattern.as_bytes(), text.as_bytes()), "as a path");
        prop_assert_eq!(now, before::branch(&pattern, &text), "as a branch");
    }

    #[test]
    fn answers_for_a_host_as_the_matcher_before_it_did(
        pattern in r"(a|b|\*|\*\*|\*\*\*|a\*|)(\.(a|b|\*|\*\*|)){0,4}", host in r"(a|b|)(\.(a|b|)){0,5}",
    ) {
        let labels = |text: &str| text.split('.').map(str::to_owned).collect::<Vec<_>>();
        let (p, h) = (labels(&pattern), labels(&host));
        let (p, h): (Vec<&str>, Vec<&str>) = (p.iter().map(String::as_str).collect(), h.iter().map(String::as_str).collect());
        prop_assert_eq!(host_matches(&pattern, &host), before::labels(&p, &h));
    }

    #[test]
    fn folders_of_a_path_are_some_or_none(pattern in r"(\*\*/|\*|a|b|/|é){0,6}", path in "[ab/é]{0,9}") {
        let either = without_some_folders(&pattern).iter().any(|pattern| glob_matches(pattern, &path));
        prop_assert_eq!(path_matches(&pattern, &path), either);
    }
}

/// `pattern` with each `**/` that stands for folders kept or left out: every pattern it is short for.
fn without_some_folders(pattern: &str) -> Vec<String> {
    pattern.split_inclusive('/').fold(vec![String::new()], |so_far, segment| {
        let kept = so_far.iter().map(|start| format!("{start}{segment}"));
        let left_out = so_far.iter().filter(|_| segment == "**/").cloned();
        kept.chain(left_out).collect()
    })
}

#[test]
fn stars_mean_what_they_did_for_branches_and_paths() {
    for (pattern, text, matched) in [
        ("feature/*", "feature/login", true),
        ("feature/*", "feature/a/b", false),
        ("feature/**", "feature/a/b", true),
        ("*-preview", "docs-preview", true),
        ("/img/*.png", "/img/a.png", true),
        ("/img/*.png", "/img/sub/a.png", false),
        ("***", "a/b", true),
        ("a**", "a", true),
        ("", "", true),
        ("", "a", false),
        ("caf*", "café", true),
    ] {
        assert_eq!(glob_matches(pattern, text), matched, "{pattern} on {text}");
    }
}

/// A byte that counts each time it is compared.
struct Counted<'a>(u8, &'a Cell<usize>);

impl PartialEq for Counted<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.1.set(self.1.get() + 1);
        self.0 == other.0
    }
}

#[test]
fn a_text_that_nearly_matches_many_stars_costs_a_step_for_each_piece_and_place() {
    let compared = Cell::new(0);
    let counted = |byte: u8| Counted(byte, &compared);
    let folders = (0..8).flat_map(|_| [Piece::Upto(counted(b'a')), Piece::Is(counted(b'a'))]);
    let nearly: Vec<Counted<'_>> = std::iter::repeat_with(|| counted(b'a')).take(2_000).collect();
    assert!(!matches(folders.chain([Piece::Is(counted(b'b'))]), &nearly), "it ends in no b");
    assert!(compared.replace(0) <= 17 * nearly.len(), "folders");
    let pattern = "**a".repeat(8) + "b";
    let pieces = pieces(&pattern).map(|piece| match piece {
        Piece::Is(byte) => Piece::Is(counted(byte)),
        Piece::Within(byte) => Piece::Within(counted(byte)),
        Piece::One => Piece::One,
        Piece::Any => Piece::Any,
        Piece::Upto(byte) => Piece::Upto(counted(byte)),
    });
    let text: Vec<Counted<'_>> = std::iter::repeat_with(|| counted(b'a')).take(2_000).collect();
    assert!(!matches(pieces, &text), "it ends in no b");
    assert!(compared.get() <= pattern.len() * text.len(), "{} comparisons", compared.get());
}
