//! Every place a server of Weft's reads a request's body otherwise than through an extractor under axum's own 2 MB
//! limit is listed here, with who may make it read one. An upload route once collected 100 MB for anyone with a token
//! before it looked at anything: forty requests at once were 4 GB, and the process of every team was gone. A new
//! limit, or a new reader, is refused until it is listed, which is when somebody asks who can reach it.

use super::{Code, line_of};
use crate::team_sql::rust::code_only;

/// What reads a body, or says how much of one may be read.
const READERS: [&str; 2] = ["DefaultBodyLimit::", "to_bytes("];
/// What reads one when it is awaited, on this line or, as rustfmt lays a long chain out, on the next.
const AWAITED: [&str; 2] = [".collect()", ".frame()"];

/// A reader of a body: its file, the call as written, and who can make it read one and what bounds them.
type Listed = (&'static str, &'static str, &'static str);

const HTTP: &str = "bins/control-plane/src/http/";

/// What is listed, each file under `bins/control-plane/src/http/` unless its path is whole.
const LISTED: &[Listed] = &[
    ("routes.rs", "DefaultBodyLimit::max(LARGEST_CLIENT_ERROR)", "anyone, 32 KB"),
    ("routes.rs", "DefaultBodyLimit::max(feedback::LARGEST_FEEDBACK_BODY)", "anyone, a few KB"),
    ("routes.rs", "DefaultBodyLimit::max(LARGEST_OPEN_BODY)", "anyone, 64 KB: below axum's own"),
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
    (
        "weft_lines.rs",
        "DefaultBodyLimit::max(weft_lines::LARGEST_BATCH)",
        "a server's own key, 512 KB: below axum's own",
    ),
    ("mcp_http.rs", "DefaultBodyLimit::max(LARGEST_MESSAGE)", "a known caller, 512 KB"),
    ("mcp_http.rs", "DefaultBodyLimit::max(LARGEST_KEYLESS_MESSAGE)", "anyone, 300 a minute an address"),
    ("mcp_http.rs", "to_bytes(response.into_body(), LARGEST_ANSWER)", "the API's own answer, not a request"),
    (
        "mcp_http.rs",
        "to_bytes(response.into_body(), LARGEST_KEYLESS_ANSWER)",
        "a keyless tool's own answer, not a request",
    ),
    ("bins/control-plane/src/inputs.rs", "to_bytes(body, LONGEST_BODY)", "a known caller, 2 MB"),
    (
        "bins/control-plane/src/idempotency.rs",
        "to_bytes(body, LONGEST)",
        "a known caller within its rate, 4 MB",
    ),
    ("bins/router/src/again.rs", "to_bytes(body, MAX_PAYLOAD_BYTES)", "this server's agent delivering a job"),
    ("bins/router/src/page_body.rs", ".frame().await", "an app's own answer, not a request, to `LARGEST`"),
];

pub(super) fn shape(code: &[Code]) -> Vec<String> {
    let read: Vec<(&str, usize, String)> = code
        .iter()
        .filter(|(file, _)| file.starts_with("bins/"))
        .flat_map(|(file, text)| {
            readers(text).into_iter().map(move |(line, call)| (file.as_str(), line, call))
        })
        .collect();
    let mut found: Vec<String> =
        read.iter().filter_map(|(file, line, call)| unlisted(file, *line, call)).collect();
    let gone = LISTED.iter().filter(|listed| !read.iter().any(|(file, _, call)| is(listed, file, call)));
    found.extend(gone.map(|(file, call, _)| {
        format!("xtask/src/security/body_limits.rs lists `{call}` in {file}, which has it no more")
    }));
    found
}

fn is((listed, reader, _): &Listed, file: &str, call: &str) -> bool {
    (*listed == file || file.strip_prefix(HTTP) == Some(listed)) && *reader == call
}

/// What is wrong with a reader of a body in `file`: that nobody listed it, or that it lifts the limit altogether.
fn unlisted(file: &str, line: usize, call: &str) -> Option<String> {
    if call.starts_with("DefaultBodyLimit::disable") {
        return Some(format!("{file}:{line}: `{call}` lets a request's body be any size: set a limit"));
    }
    if LISTED.iter().any(|listed| is(listed, file, call)) {
        return None;
    }
    Some(format!(
        "{file}:{line}: `{call}` reads a body past axum's own limit: look up what the request is about before reading, \
         read no more than it says, and list it in xtask/src/security/body_limits.rs with who may make it read"
    ))
}

/// Each reader of a body in `text`: its line and its call, on one line however it is laid out. What a comment or a
/// string says reads nothing.
fn readers(text: &str) -> Vec<(usize, String)> {
    // Few files hold one, and only those are read letter by letter.
    if places(text).next().is_none() {
        return Vec::new();
    }
    let code = code_only(text);
    places(&code).map(|(at, reader)| (line_of(&code, at), call_at(&code, at, reader))).collect()
}

/// Where each reader is, and which it is.
fn places(text: &str) -> impl Iterator<Item = (usize, &'static str)> + '_ {
    let named = READERS.into_iter().flat_map(move |reader| {
        text.match_indices(reader).filter_map(move |(at, _)| {
            // `into_bytes(` is no reader.
            let goes_on = |before: &str| before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
            (!text.get(..at).is_some_and(goes_on)).then_some((at, reader))
        })
    });
    let awaited = AWAITED.into_iter().flat_map(move |reader| {
        text.match_indices(reader).filter_map(move |(at, _)| {
            let after = text.get(at + reader.len()..).unwrap_or_default();
            // A comment may stand between the two: `code_only` takes it out.
            let next = after.trim_start();
            [".await", "//", "/*"].iter().any(|goes_on| next.starts_with(goes_on)).then_some((at, reader))
        })
    });
    named.chain(awaited)
}

/// The call that starts at `at`, to the parenthesis that ends it, on one line.
fn call_at(code: &str, at: usize, reader: &str) -> String {
    if AWAITED.contains(&reader) {
        return format!("{reader}.await");
    }
    let mut depth = 0u32;
    let mut call = String::new();
    for c in code.get(at..).unwrap_or_default().chars() {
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
    let one_line = call.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.replace("( ", "(").replace(", )", ")").replace(" )", ")")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is refused of `text` in `file`, each with its line; what is listed and not there is another test's.
    fn refused(file: &str, text: &str) -> Vec<String> {
        let mut found = shape(&[(file.to_owned(), text.to_owned())]);
        found.retain(|problem| !problem.starts_with("xtask/"));
        found
    }

    #[test]
    fn refuses_a_limit_nobody_listed_and_a_body_read_with_none() {
        let route = "\n    .route(\"/v1/big\", put(big).layer(DefaultBodyLimit::max(100 * mb(1))))\n";
        let found = refused("bins/control-plane/src/http/big.rs", route);
        assert!(found[0].contains("big.rs:2: `DefaultBodyLimit::max(100 * mb(1))` reads"), "{found:?}");
        for reader in [
            "let whole = to_bytes(body, usize::MAX).await;",
            "let whole = body.collect().await;",
            "while let Some(piece) = body.frame().await {",
            "let whole = request\n    .into_body()\n    .collect()\n    .await?;",
            "let whole = body\n    .collect() // the \"whole\n    .await?;",
        ] {
            assert_eq!(refused("bins/agent/src/x.rs", reader).len(), 1, "{reader}");
        }
        for not_one in ["let message = said.into_bytes();", "let all: Vec<_> = said.iter().collect();"] {
            assert!(refused("bins/agent/src/x.rs", not_one).is_empty(), "{not_one}");
        }
        let lifted = refused("bins/control-plane/src/http/routes.rs", "DefaultBodyLimit::disable()");
        assert!(lifted[0].contains("any size"), "{lifted:?}");
    }

    #[test]
    fn takes_a_listed_limit_in_its_own_file_alone_however_it_is_laid_out() {
        for listed in [
            "axum::extract::DefaultBodyLimit::max(LARGEST_CLIENT_ERROR)",
            "axum::extract::DefaultBodyLimit::max(\n    LARGEST_CLIENT_ERROR,\n)",
        ] {
            assert!(refused("bins/control-plane/src/http/routes.rs", listed).is_empty(), "{listed}");
            assert_eq!(refused("bins/control-plane/src/http/other.rs", listed).len(), 1, "{listed}");
        }
    }

    /// Neither refuses anything, nor stands in for a limit that is listed and gone.
    #[test]
    fn reads_nothing_from_a_comment_or_a_string() {
        let call = "to_bytes(body, MAX_PAYLOAD_BYTES)";
        for said in [
            format!("let x = 1; // it's {call}"),
            format!("/* one \" /* two */ {call} */"),
            format!("let x = \"{call}\";"),
            format!("let x = r#\"a \"quoted\" {call}\"#;"),
        ] {
            let found = shape(&[("bins/router/src/again.rs".to_owned(), said.clone())]);
            assert_eq!(found.len(), LISTED.len(), "{said}: {found:?}");
        }
        // Nor does a quote that opens no string hide the code after it.
        for before in ["let q = '\"';", "let q = b'\"';", "// say \"no\n", "fn f<'a>(x: &'a str) {}"] {
            let found = refused("bins/agent/src/x.rs", &format!("{before} let all = to_bytes(body, 9);"));
            assert_eq!(found.len(), 1, "{before}: {found:?}");
        }
    }

    #[test]
    fn refuses_a_listed_reader_that_is_gone() {
        let found =
            shape(&[("bins/router/src/again.rs".to_owned(), "to_bytes(body, MAX_PAYLOAD_BYTES)".to_owned())]);
        assert_eq!(found.len(), LISTED.len() - 1, "{found:?}");
        assert!(found[0].contains("which has it no more"), "{found:?}");
    }
}
