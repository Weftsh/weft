//! HTTP's rules for what a browser takes and already has, as every Weft server that sends files follows them:
//! the dashboard's at the control plane, a build's at the router.

/// Whether an `Accept-Encoding` (each of its header values) takes `encoding`: named, and not with `q=0`.
pub fn takes_encoding<'a>(accept_encoding: impl IntoIterator<Item = &'a str>, encoding: &str) -> bool {
    accept_encoding.into_iter().flat_map(|value| value.split(',')).any(|item| {
        let mut parts = item.split(';').map(str::trim);
        let named = parts.next().is_some_and(|name| name.eq_ignore_ascii_case(encoding));
        named
            && parts
                .all(|part| part.strip_prefix("q=").is_none_or(|q| q.parse::<f32>().is_ok_and(|q| q > 0.0)))
    })
}

/// Whether an `If-None-Match` names `tag` (weakly: `W/` aside) or anything (`*`): the browser has it already.
pub fn has_already(if_none_match: &str, tag: &str) -> bool {
    let tag = tag.trim_start_matches("W/");
    if_none_match
        .split(',')
        .map(|name| name.trim().trim_start_matches("W/"))
        .any(|name| name == tag || name == "*")
}

/// A tag for a file's bytes as they are now, from its size and when it was written (nanoseconds since the
/// epoch), and for the copy sent (`encoding`): cheap to make, as nothing is read, and new whenever the file is
/// written again.
pub fn file_tag(len: u64, written_nanos: u128, encoding: Option<&str>) -> String {
    let copy = encoding.map(|encoding| format!("-{encoding}")).unwrap_or_default();
    format!("\"{len:x}-{written_nanos:x}{copy}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_what_is_named_unless_its_quality_is_zero() {
        assert!(takes_encoding(["gzip, deflate, br, zstd"], "br"));
        assert!(takes_encoding(["deflate", "GZIP;q=0.8"], "gzip"));
        assert!(!takes_encoding(["br;q=0, gzip"], "br"));
        assert!(!takes_encoding(["br; q=0.0"], "br"));
        assert!(!takes_encoding(["identity", ""], "gzip"));
        assert!(!takes_encoding(["x-gzip"], "gzip"));
        assert!(!takes_encoding(["gzip;q=nonsense"], "gzip"));
        assert!(!takes_encoding(std::iter::empty::<&str>(), "gzip"));
    }

    #[test]
    fn a_browser_has_a_copy_its_if_none_match_names() {
        let tag = file_tag(1992, 0x18ed, Some("br"));
        assert_eq!(tag, "\"7c8-18ed-br\"");
        assert!(has_already(&tag, &tag));
        assert!(has_already(&format!("\"other\", W/{tag}"), &tag));
        assert!(has_already("*", &tag));
        assert!(!has_already(&file_tag(1992, 0x18ed, None), &tag), "the plain copy is another");
        assert!(!has_already(&file_tag(1992, 0x18ee, Some("br")), &tag), "written again");
        assert!(!has_already("", &tag));
    }
}
