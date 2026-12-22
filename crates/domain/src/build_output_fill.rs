//! What a matching route fills in from what its source and its conditions captured, and from the variables it lists
//! (decision 0154): its destination, its headers, its transforms' arguments, and what it ends on by itself.

use super::{Compiled, OutputOutcome, check::Captured};
use crate::Transform;
use crate::filled::Filled;

/// `text` with `$1`… and `$name` filled from what `route` captured, its conditions' named groups before its source's
/// of the same name, then `$NAME` from `env`, a variable it lists, unless it captured that name: in one pass, so what
/// a request's value or a variable brings in is never read for more of them.
pub(super) fn fill(
    text: &str,
    captured: Option<&Captured<'_>>,
    route: &Compiled,
    env: &[(String, String)],
) -> Filled {
    // Each name, its value, and whether that is the deploy's own: a variable's, not what the request brought.
    let mut names: Vec<(&str, &str, bool)> =
        captured.iter().flat_map(|c| &c.named).map(|(n, v)| (n.as_str(), v.as_str(), false)).collect();
    if let Some(captured) = captured {
        for name in route.pattern.iter().flat_map(|pattern| pattern.capture_names().flatten()) {
            if !names.iter().any(|(known, ..)| *known == name) {
                names.push((name, captured.source.name(name).map_or("", |m| m.as_str()), false));
            }
        }
    }
    for (name, value) in env {
        if !names.iter().any(|(known, ..)| *known == name) {
            names.push((name, value, true));
        }
    }
    names.sort_by_key(|(name, ..)| std::cmp::Reverse(name.len()));
    let mut out = Filled::default();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_own(&rest[..at]);
        let after = &rest[at + 1..];
        if let Some((name, value, own)) = names.iter().find(|(name, ..)| after.starts_with(name)) {
            if *own {
                out.push_own(value);
            } else {
                out.push_asked(value);
            }
            rest = &after[name.len()..];
            continue;
        }
        let Some(captured) = captured else {
            out.push_own("$");
            rest = after;
            continue;
        };
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let group = (1..=digits).rev().find_map(|len| {
            let index =
                after[..len].parse::<usize>().ok().filter(|i| (1..captured.source.len()).contains(i))?;
            Some((len, captured.source.get(index).map_or("", |m| m.as_str())))
        });
        if let Some((len, value)) = group {
            out.push_asked(value);
            rest = &after[len..];
        } else {
            out.push_own("$");
            rest = after;
        }
    }
    out.push_own(rest);
    out
}

/// `route`'s headers, each with what its source captured filled in, as Vercel fills them (a redirect's `Location`
/// among them, which the router sends with the rest).
pub(super) fn filled_headers<'a>(
    route: &'a Compiled,
    captures: Option<&'a Captured<'_>>,
) -> impl Iterator<Item = (String, String)> + 'a {
    route.entry.headers.iter().map(move |(name, value)| {
        let value = fill(value, captures, route, &route.env);
        let location = name.eq_ignore_ascii_case("location");
        (name.clone(), if location { value.into_location() } else { value.into_text() })
    })
}

/// What a matching route ends on by itself: a redirect, or a status with no destination.
pub(super) fn ends(route: &Compiled, captures: &Captured<'_>) -> Option<OutputOutcome> {
    let status = route.entry.status?;
    let location = route.entry.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("location"));
    if let Some((_, location)) = location {
        let location = fill(location, Some(captures), route, &route.env).into_location();
        return Some(OutputOutcome::Redirect { location, status });
    }
    route.entry.dest.is_none().then_some(OutputOutcome::Status(status))
}

/// `route`'s transforms, each argument with what its source captured and the variables the transform lists filled in.
pub(super) fn filled_transforms(route: &Compiled, captures: Option<&Captured<'_>>) -> Vec<Transform> {
    let listed = route.transform_env.iter().map(Vec::as_slice).chain(std::iter::repeat(&[][..]));
    route
        .entry
        .transforms
        .iter()
        .zip(listed)
        .map(|(t, env)| Transform {
            args: t.args.iter().map(|arg| fill(arg, captures, route, env).into_text()).collect(),
            ..t.clone()
        })
        .collect()
}
