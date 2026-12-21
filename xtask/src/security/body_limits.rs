//! Every place a server of Weft's reads a request's body otherwise than through an extractor under axum's own 2 MB
//! limit is listed here, with who may make it read one. An upload route once collected 100 MB for anyone with a token
//! before it looked at anything: forty requests at once were 4 GB, and the process of every team was gone. A new
//! limit, or a new reader, is refused until it is listed, which is when somebody asks who can reach it.

use super::{Code, line_of};

/// What reads a body, or says how much of one may be read.
const READERS: [&str; 4] = ["DefaultBodyLimit::", "to_bytes(", ".collect().await", ".frame().await"];

/// A reader of a body: its file, the call as written, and who can make it read one and what bounds them.
type Listed = (&'static str, &'static str, &'static str);

const HTTP: &str = "bins/control-plane/src/http/";

/// What is listed, each file under `bins/control-plane/src/http/` unless its path is whole.
const LISTED: &[Listed] = &[
    ("routes.rs", "DefaultBodyLimit::max(LARGEST_CLIENT_ERROR)", "anyone, 32 KB"),
    ("routes.rs", "DefaultBodyLimit::max(feedback::LARGEST_FEEDBACK_BODY)", "anyone, a few KB"),
    ("tools/mod.rs", "DefaultBodyLimit::max(vercel_json::LARGEST_BODY)", "anyone, within the tools' rate"),
    ("tools/mod.rs", "DefaultBodyLimit::max(vercel_savings::LARGEST_BODY)", "anyone, within the tools' rate"),
    ("tools/mod.rs", "DefaultBodyLimit::max(vps_size::LARGEST_BODY)", "anyone, within the tools' rate"),
    ("tools/mod.rs", "DefaultBodyLimit::max(domain_check::LARGEST_BODY)", "anyone, within the tools' rate"),
    (
        "tools/mod.rs",
        "DefaultBodyLimit::max(nextjs_dockerfile::LARGEST_BODY)",
        "anyone, within the tools' rate",
    ),
    (
        "uploads.rs",
        ".frame().await",
        "a team's own upload, looked up first, to its declared size, in room of its own",
    ),
    ("call_signature.rs", "to_bytes(body, BODY_LIMIT)", "a server's own key, 2 MB"),
    ("mcp_http.rs", "to_bytes(response.into_body(), LARGEST_ANSWER)", "the API's own answer, not a request"),
    ("page_policy.rs", "to_bytes(body, LARGEST_PAGE)", "the control plane's own page, not a request"),
    ("bins/control-plane/src/scopes.rs", "to_bytes(body, LONGEST_BODY)", "a known caller, 1 MB"),
    (
        "bins/control-plane/src/idempotency.rs",
        "to_bytes(body, LONGEST)",
        "a known caller within its rate, 4 MB",
    ),
    ("bins/router/src/again.rs", "to_bytes(body, MAX_PAYLOAD_BYTES)", "this server's agent delivering a job"),
    ("bins/router/src/page_body.rs", ".frame().await", "an app's own answer, not a request, to `LARGEST`"),
];

pub(super) fn shape(code: &[Code]) -> Vec<String> {
    let texts: Vec<&Code> = code.iter().filter(|(file, _)| file.starts_with("bins/")).collect();
    let mut found: Vec<String> = texts.iter().flat_map(|(file, text)| unlisted(file, text)).collect();
    found.extend(
        LISTED.iter().filter(|listed| !texts.iter().any(|(file, text)| reads(listed, file, text))).map(
            |(file, call, _)| {
                format!("xtask/src/security/body_limits.rs lists `{call}` in {file}, which has it no more")
            },
        ),
    );
    found
}

fn reads((listed, call, _): &Listed, file: &str, text: &str) -> bool {
    (*listed == file || file.strip_prefix(HTTP) == Some(listed)) && text.contains(call)
}

/// Each reader of a body in `file` that is not listed, and any that lifts the limit altogether.
fn unlisted(file: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for reader in READERS {
        for (at, _) in text.match_indices(reader) {
            // `into_bytes(` is no reader; `body.frame()` is.
            let goes_on = |before: &str| before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
            if !reader.starts_with('.') && text.get(..at).is_some_and(goes_on) {
                continue;
            }
            let call = call_at(text, at, reader);
            let line = line_of(text, at);
            if call.starts_with("DefaultBodyLimit::disable") {
                found.push(format!("{file}:{line}: `{call}` lets a request's body be any size: set a limit"));
            } else if !LISTED.iter().any(|listed| listed.1 == call && reads(listed, file, text)) {
                found.push(format!(
                    "{file}:{line}: `{call}` reads a body past axum's own limit: look up what the request is about \
                     before reading, read no more than it says, and list it in xtask/src/security/body_limits.rs with \
                     who may make it read"
                ));
            }
        }
    }
    found
}

/// The call that starts at `at`, to the parenthesis that ends it.
fn call_at(text: &str, at: usize, reader: &str) -> String {
    if !reader.contains("::") && !reader.ends_with('(') {
        return reader.to_owned();
    }
    let mut depth = 0u32;
    let mut call = String::new();
    for c in text.get(at..).unwrap_or_default().chars() {
        call.push(c);
        match c {
            '(' => depth += 1,
            ')' if depth <= 1 => break,
            ')' => depth -= 1,
            // The type named on its own, in a `use`.
            ';' | ',' | '}' if depth == 0 => break,
            _ => {}
        }
    }
    call
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_limit_nobody_listed_and_a_body_read_with_none() {
        let route = "    .route(\"/v1/big\", put(big).layer(DefaultBodyLimit::max(100 * mb(1))))\n";
        let found = unlisted("bins/control-plane/src/http/big.rs", route);
        assert!(found[0].contains("big.rs:1: `DefaultBodyLimit::max(100 * mb(1))` reads"), "{found:?}");
        for reader in [
            "let whole = to_bytes(body, usize::MAX).await;",
            "let whole = body.collect().await;",
            "while let Some(piece) = body.frame().await {",
        ] {
            assert_eq!(unlisted("bins/agent/src/x.rs", reader).len(), 1, "{reader}");
        }
        assert!(unlisted("bins/agent/src/x.rs", "let message = said.into_bytes();").is_empty());
        let lifted = unlisted("bins/control-plane/src/http/mod.rs", "DefaultBodyLimit::disable()");
        assert!(lifted[0].contains("any size"), "{lifted:?}");
        // Listed in one file, it is still refused in another.
        let elsewhere = "axum::extract::DefaultBodyLimit::max(LARGEST_CLIENT_ERROR)";
        assert!(unlisted("bins/control-plane/src/http/mod.rs", elsewhere).is_empty());
        assert_eq!(unlisted("bins/control-plane/src/http/other.rs", elsewhere).len(), 1);
    }

    #[test]
    fn refuses_a_listed_reader_that_is_gone() {
        let found =
            shape(&[("bins/router/src/again.rs".to_owned(), "to_bytes(body, MAX_PAYLOAD_BYTES)".to_owned())]);
        assert_eq!(found.len(), LISTED.len() - 1, "{found:?}");
        assert!(found[0].contains("which has it no more"), "{found:?}");
    }
}
