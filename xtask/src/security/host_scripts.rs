//! What the scripts Weft writes beside a build (the hosts that run people's functions, in `bins/agent/src` and
//! `crates/adapters/frameworks/src`) may not do with what a visitor sends. Each is JavaScript that reads as right and was
//! wrong in more than one of them.

use std::path::Path;

use crate::scan::strip_all_ts_comments;
use crate::web_graph::past_comments;

/// The folders whose scripts are written beside builds.
const HOSTS: [&str; 2] = ["bins/agent/src/", "crates/adapters/frameworks/src/"];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    texts(root, files).flat_map(|(file, text)| refused(&file, &text)).collect()
}

/// Each script written beside a build, and what it says.
pub(super) fn texts(root: &Path, files: &[String]) -> impl Iterator<Item = (String, String)> {
    let read = |file: &String| Some((file.clone(), std::fs::read_to_string(root.join(file)).ok()?));
    files.iter().filter(|file| is_script(file)).filter_map(read)
}

fn is_script(file: &str) -> bool {
    [".mjs", ".cjs", ".js"].iter().any(|kind| file.ends_with(kind))
        && HOSTS.iter().any(|dir| file.starts_with(dir))
}

/// Whether `line` of a script is more than a comment.
pub(super) fn is_code(line: &str) -> bool {
    !line.trim_start().starts_with("//") && !line.trim_start().starts_with('*')
}

/// Each line of a host's script that does what none may.
fn refused(file: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut resolved = resolve_what_was_asked(text);
    // Few scripts do, in a comment or not, so few have their comments read out.
    if !resolved.is_empty() {
        resolved = resolve_what_was_asked(&strip_all_ts_comments(text));
    }
    for (at, line) in text.lines().enumerate().filter(|(_, line)| is_code(line)) {
        let mut refuse = |why: &str| found.push(format!("{file}:{}: {why}", at + 1));
        if resolved.contains(&at) {
            refuse(
                "a visitor's path resolved against the app's address can name another host: join them, \
                 `new URL(origin + req.url)` (decision 0023)",
            );
        }
        if line.contains(".pipe(") {
            refuse(
                "`.pipe` tells nobody of a stream that fails or stops half way, and whoever waits for the rest waits \
                 for ever: use `pipeline` (decision 0159)",
            );
        }
    }
    found
}

/// The lines of `code`, counted from 0, with a call that resolves a request's own path against an address:
/// `new URL(req.url, base)`. A comma with nothing behind it brings no address.
fn resolve_what_was_asked(code: &str) -> Vec<usize> {
    let resolves = |given: &str| {
        let given = past_comments(given);
        let first = given.split([',', ')']).next().unwrap_or_default();
        let base = given.get(first.len()..).and_then(|rest| rest.strip_prefix(',')).map(past_comments);
        first.contains(".url") && base.is_some_and(|base| !base.starts_with(')'))
    };
    code.match_indices("new URL(")
        .filter_map(|(at, call)| Some((code.get(..at)?, code.get(at + call.len()..)?)))
        .filter(|(_, given)| resolves(given))
        .map(|(before, _)| before.matches('\n').count())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::in_every_layout;

    #[test]
    fn reads_every_script_written_beside_a_build_whatever_its_kind() {
        assert!(is_script("bins/agent/src/functions.mjs"));
        assert!(is_script("crates/adapters/frameworks/src/gatsby-ssr.cjs"));
        assert!(!is_script("bins/agent/src/hosts.rs") && !is_script("web/site/tests/serve.mjs"));
    }

    #[test]
    fn refuses_a_visitors_path_resolved_against_the_apps_address() {
        let was = "  const url = new URL(req.url, `${proto}://${host}`);";
        let found = refused("bins/agent/src/functions.mjs", &format!("// new URL(req.url, base)\n{was}"));
        assert!(found.len() == 1 && found[0].starts_with("bins/agent/src/functions.mjs:2: "), "{found:?}");
        let was = "    const request = new Request(new URL(req.url, origin), init);";
        assert_eq!(refused("a.mjs", was).len(), 1);
        for fine in [
            "const url = new URL(request.url);",
            "const url = new URL(\n  origin + req.url,\n);",
            "const url = new URL(\n  origin + req.url, // joined\n  /* no base */\n);",
            "return new Request(`${proto}://${host}${req.url}`, { method: req.method });",
            "names.map((name) => new URL(name, base))",
            "new URL('./helpers.mjs', import.meta.url)",
        ] {
            assert_eq!(refused("a.mjs", fine), Vec::<String>::new(), "{fine}");
        }
    }

    #[test]
    fn sees_a_visitors_path_in_every_layout_and_names_the_line_of_the_call() {
        let passed_over = [
            ("by a name", "the call does not say then that it is a visitor's path"),
            ("type arguments", "`URL` takes none"),
        ];
        in_every_layout("\nnew URL(req.url, base)", "req.url", &passed_over, |text| {
            let found = refused("a.mjs", text);
            found.len() == 1 && found[0].starts_with("a.mjs:2: a visitor's path")
        });
        for comment in [
            "/* new URL(req.url, base) */",
            "/*\n new URL(req.url, base)\n*/",
            "go(); // new URL(req.url, b)",
        ] {
            assert_eq!(refused("a.mjs", comment), Vec::<String>::new(), "{comment}");
        }
    }

    #[test]
    fn refuses_a_stream_handed_on_with_no_word_of_its_failing() {
        for was in [
            "    answer.pipe(res);",
            "    if (request.body) Readable.fromWeb(request.body).pipe(sent);",
            "  req.pipe(upstream);",
        ] {
            let found = refused("bins/agent/src/on-bun.mjs", was);
            assert!(found.len() == 1 && found[0].contains("use `pipeline`"), "{was}: {found:?}");
        }
        for fine in
            ["pipeline(answer, res, () => undefined);", " * where `.pipe(` leaves an error", "// a.pipe(b)"]
        {
            assert_eq!(refused("a.mjs", fine), Vec::<String>::new(), "{fine}");
        }
    }
}
