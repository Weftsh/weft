//! The route a request is counted under in a project's full metrics (decision 0099): its path, with each segment
//! that looks like an id made `:id`, so `/orders/1234` and `/orders/98` are one route. A query is never part of it:
//! it carries tokens.

/// What every route a minute did not keep is counted as.
pub const OTHER_ROUTES: &str = "(other)";

/// The longest route kept, in bytes; a longer one ends in `…`.
const LONGEST: usize = 120;

/// The route `path` is counted under.
#[must_use]
pub fn metric_route(path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let segments: Vec<&str> =
        path.split('/').map(|segment| if is_id(segment) { ":id" } else { segment }).collect();
    let route = segments.join("/");
    let route = if route.starts_with('/') { route } else { format!("/{route}") };
    shortened(&route, LONGEST)
}

/// The start of `text` up to `most` bytes, on a character's edge, ending in `…` when cut.
#[must_use]
pub fn shortened(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// Whether a path's segment reads as an id rather than a name: digits, a UUID, a long hex string, or anything longer
/// than a name is.
fn is_id(segment: &str) -> bool {
    let hex = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit());
    let digits = !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit());
    let uuid = segment.len() == 36
        && segment.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && hex(&segment.replace('-', ""));
    digits || uuid || (segment.len() >= 16 && hex(segment)) || segment.len() > 40
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_ids_one_route_and_leaves_names_as_they_are() {
        for (path, route) in [
            ("/", "/"),
            ("/orders/1234", "/orders/:id"),
            ("/orders/98/items", "/orders/:id/items"),
            ("/users/3f2b8c1e-9a4d-4e2f-8b1a-0c9d7e6f5a4b", "/users/:id"),
            ("/blobs/9f86d081884c7d659a2feaa0c55ad015", "/blobs/:id"),
            ("/assets/app-4f3a.js", "/assets/app-4f3a.js"),
            ("/about", "/about"),
            ("/api/v2/cafe", "/api/v2/cafe"),
        ] {
            assert_eq!(metric_route(path), route, "{path}");
        }
    }

    #[test]
    fn never_keeps_a_query_or_a_fragment() {
        assert_eq!(metric_route("/orders/98?token=hunter2"), "/orders/:id");
        assert_eq!(metric_route("/docs#secret"), "/docs");
    }

    #[test]
    fn makes_a_very_long_segment_an_id_and_cuts_a_very_long_route() {
        assert_eq!(metric_route(&format!("/s/{}", "a".repeat(41))), "/s/:id");
        let long = format!("/{}", ["section"; 30].join("/"));
        let route = metric_route(&long);
        assert!(route.ends_with('…') && route.len() <= LONGEST + '…'.len_utf8(), "{route}");
        assert_eq!(shortened("héllo", 2), "h…");
    }
}
