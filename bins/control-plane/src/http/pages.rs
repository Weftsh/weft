//! The few pages the control plane serves to browsers (signing in), until the dashboard does.

/// Text made safe to put in HTML.
pub(super) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A whole page, its title and `body` in its one `main` landmark: `body` is HTML the caller has escaped.
pub(super) fn page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" \
         content=\"width=device-width, initial-scale=1\"><title>{title} · Weft</title><style>body{{font: 16px/1.5 \
         system-ui, sans-serif; max-width: 40rem; margin: 4rem auto; padding: 0 1rem; color: #111214}} button{{font: \
         inherit; padding: .6rem 1rem; border-radius: 8px; border: 0; background: #111214; color: #fff}}</style>\
         </head><body><main><h1>{title}</h1>{body}</main></body></html>",
        title = escape(title)
    )
}

/// Percent-encodes everything but unreserved characters, for a query string.
pub(super) fn query_value(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// One field of an `application/x-www-form-urlencoded` body, decoded.
pub(super) fn form_field(body: &str, name: &str) -> Option<String> {
    let raw = body.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))?;
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 2;
            }
            _ => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_what_html_would_read_as_markup() {
        assert_eq!(escape("<a href=\"x\">&</a>"), "&lt;a href=&quot;x&quot;&gt;&amp;&lt;/a&gt;");
    }

    #[test]
    fn puts_what_it_shows_in_one_main_landmark() {
        let html = page("Let a program in", "<p>Asks</p>");
        assert_eq!(html.matches("<main>").count(), 1, "{html}");
        assert!(html.contains("<body><main><h1>Let a program in</h1><p>Asks</p></main></body>"), "{html}");
    }

    #[test]
    fn reads_back_what_it_encodes() {
        let value = "/v1/auth/cli?port=5&state=a b";
        let body = format!("next={}&other=1", query_value(value));
        assert_eq!(form_field(&body, "next").as_deref(), Some(value));
        assert_eq!(form_field("a=1+2", "a").as_deref(), Some("1 2"));
        assert_eq!(form_field("a=%zz", "a"), None);
    }
}
