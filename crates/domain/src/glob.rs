//! The one matcher of patterns with `*` and `**`: image hosts and paths (`remote_images`), branches (`deploy_spec`),
//! functions (`function_limits`) and a repository's files (`deploy_paths`).
//!
//! What is matched comes from outside (a visitor's image URL, a pushed branch), so its cost is bounded by how it is
//! built: it walks the pattern once and keeps, for each piece, every place in the text the pieces so far can end. That is
//! at most a step for each piece and each place. Trying each way a `**` could end in turn, as each of these did before,
//! costs the text's length to the power of the stars.

/// One piece of a pattern over a text made of `T`: bytes, or a host's labels.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece<T> {
    /// Exactly this.
    Is(T),
    /// Any one.
    One,
    /// Any run, empty too, that this is not in: `*` stays within a path's segment.
    Within(T),
    /// Any run, empty too.
    Any,
    /// Nothing, or any run that ends in this: `**/` is any folders, none too.
    Upto(T),
}

/// Whether `pieces` match the whole of `text`.
fn matches<T: PartialEq>(pieces: impl IntoIterator<Item = Piece<T>>, text: &[T]) -> bool {
    // Whether the pieces so far can match the first `i` of the text, for each `i` from none to all of it.
    let mut ends: Vec<bool> = std::iter::once(true).chain(text.iter().map(|_| false)).collect();
    for piece in pieces {
        // Whether it can end before the item at hand: before this piece, and with it.
        let (mut before, mut with) = (false, false);
        // `reached`: whether it can end anywhere yet. `begun`: whether it can start anywhere before the item at hand.
        let (mut reached, mut begun) = (false, false);
        let items = std::iter::once(None).chain(text.iter().map(Some));
        for (end, item) in ends.iter_mut().zip(items) {
            let here = *end;
            with = match (&piece, item) {
                (Piece::Is(this), Some(item)) => before && this == item,
                (Piece::One, Some(_)) => before,
                (Piece::Is(_) | Piece::One, None) => false,
                (Piece::Within(no), Some(item)) => here || (with && no != item),
                (Piece::Any, Some(_)) => here || with,
                (Piece::Upto(last), Some(item)) => here || (begun && last == item),
                (Piece::Within(_) | Piece::Any | Piece::Upto(_), None) => here,
            };
            begun |= here;
            before = here;
            *end = with;
            reached |= with;
        }
        if !reached {
            return false;
        }
    }
    ends.last().copied().unwrap_or(false)
}

/// A pattern's pieces over bytes: `**` is anything, `*` anything but `/`, and everything else itself.
fn pieces(pattern: &str) -> impl Iterator<Item = Piece<u8>> {
    let mut left = pattern.as_bytes();
    std::iter::from_fn(move || {
        let (piece, rest) = match left {
            [] => return None,
            [b'*', b'*', rest @ ..] => (Piece::Any, rest),
            [b'*', rest @ ..] => (Piece::Within(b'/'), rest),
            [byte, rest @ ..] => (Piece::Is(*byte), rest),
        };
        left = rest;
        Some(piece)
    })
}

/// Whether `pattern` matches the whole of `text`: `*` is any run of characters except `/`, `**` any run at all, and
/// everything else is literal.
pub fn glob_matches(pattern: &str, text: &str) -> bool {
    matches(pieces(pattern), text.as_bytes())
}

/// Whether `pattern` matches the whole of `path`, a file's in a repository: as [`glob_matches`], but `**/` in the place of
/// a folder is any number of them, none too, so that `**/*.md` matches `README.md`.
pub fn path_matches(pattern: &str, path: &str) -> bool {
    let pieces = pattern.split_inclusive('/').flat_map(|segment| match segment {
        "**/" => vec![Piece::Upto(b'/')],
        segment => pieces(segment).collect(),
    });
    matches(pieces, path.as_bytes())
}

/// Whether `pattern` matches a host, label by label: `*` is one label, `**` one or more, and everything else a label.
pub fn host_matches(pattern: &str, host: &str) -> bool {
    let pieces = pattern.split('.').flat_map(|label| match label {
        "**" => vec![Piece::One, Piece::Any],
        "*" => vec![Piece::One],
        label => vec![Piece::Is(label)],
    });
    matches(pieces, &host.split('.').collect::<Vec<_>>())
}

#[cfg(test)]
#[path = "glob_tests.rs"]
mod tests;
