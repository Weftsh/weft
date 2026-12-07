//! Percent-encoding as RFC 3986 reads it: `%` and two hexadecimal digits stand for one byte, and nothing else does.
//! One reader for every place the router decodes what a visitor wrote, so a path, an image's URL and where sign-in
//! sends someone back are read alike (the fuzz targets found three readers that each took `%+2` or a lone `%E` for a
//! byte).

/// What a `%` that is not followed by two hexadecimal digits means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Malformed {
    /// The text is refused: a path or a URL the router would act on must not be guessed at.
    Refuse,
    /// The `%` is kept as written, as browsers keep it.
    Keep,
}

/// `text` decoded: each `%` and two hexadecimal digits as their byte, `+` as a space when `plus_is_space` (a query's
/// form encoding), and the result as UTF-8; `None` when it is not UTF-8, or a `%` is malformed and refused.
pub(crate) fn decode(text: &str, plus_is_space: bool, malformed: Malformed) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        match (byte, escaped(after)) {
            (b'%', Some(value)) => {
                out.push(value);
                rest = after.get(2..).unwrap_or_default();
                continue;
            }
            (b'%', None) if malformed == Malformed::Refuse => return None,
            (b'+', _) if plus_is_space => out.push(b' '),
            (other, _) => out.push(other),
        }
        rest = after;
    }
    String::from_utf8(out).ok()
}

/// The first parameter `name` in `uri`'s query, decoded as a form's: `+` a space.
pub(crate) fn parameter(uri: &axum::http::Uri, name: &str, malformed: Malformed) -> Option<String> {
    let raw = uri.query()?.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))?;
    decode(raw, true, malformed)
}

/// The byte two hexadecimal digits at the start of `bytes` stand for.
fn escaped(bytes: &[u8]) -> Option<u8> {
    let [high, low, ..] = *bytes else { return None };
    let digit = |b: u8| char::from(b).to_digit(16).and_then(|d| u8::try_from(d).ok());
    Some(digit(high)? << 4 | digit(low)?)
}

#[cfg(test)]
mod tests {
    use axum::http::Uri;

    fn query(text: &str) -> Uri {
        Uri::try_from(format!("/x?{text}")).unwrap()
    }

    #[test]
    fn a_path_segment_with_a_malformed_escape_names_no_file() {
        assert_eq!(crate::files::decode("a%20b"), Some("a b".to_owned()));
        assert_eq!(crate::files::decode("%2e%2E"), Some("..".to_owned()));
        // Found by the url_path fuzz target: `+2` is not two hexadecimal digits, whatever Rust's parser makes of it.
        assert_eq!(crate::files::decode("%+2"), None);
        assert_eq!(crate::files::decode("%-1"), None);
        assert_eq!(crate::files::decode("a%2"), None);
        assert_eq!(crate::files::decode("%zz"), None);
    }

    #[test]
    fn an_image_parameter_with_a_malformed_escape_is_refused() {
        assert_eq!(crate::images::parameter(&query("url=%2Fa+b.png"), "url"), Some("/a b.png".to_owned()));
        // Found by the query fuzz target: one digit at the end is not two.
        assert_eq!(crate::images::parameter(&query("next=%E"), "next"), None);
        assert_eq!(crate::images::parameter(&query("w=%+6"), "w"), None);
        assert_eq!(crate::images::parameter(&query("url=%"), "url"), None);
    }

    #[test]
    fn a_preview_parameter_keeps_a_malformed_escape_as_it_was_written() {
        assert_eq!(
            crate::preview::query(&query("next=%2Fdash%3Fa%3D1"), "next"),
            Some("/dash?a=1".to_owned())
        );
        assert_eq!(crate::preview::query(&query("next=%+2"), "next"), Some("% 2".to_owned()));
        assert_eq!(crate::preview::query(&query("next=a%E"), "next"), Some("a%E".to_owned()));
        assert_eq!(crate::preview::query(&query("next=%-1"), "next"), Some("%-1".to_owned()));
    }
}
