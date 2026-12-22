//! What the scripts Weft writes beside a build (the hosts that run people's functions, `bins/agent/src/*.mjs` and
//! `crates/adapters/frameworks/src/*.mjs`) may not do with what a visitor sends. Each is JavaScript that reads as right
//! and was wrong in more than one of them.

use std::path::Path;

/// The folders whose scripts are written beside builds.
const HOSTS: [&str; 2] = ["bins/agent/src/", "crates/adapters/frameworks/src/"];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    texts(root, files).flat_map(|(file, text)| refused(&file, &text)).collect()
}

/// Each script written beside a build, and what it says.
pub(super) fn texts(root: &Path, files: &[String]) -> impl Iterator<Item = (String, String)> {
    let script = |file: &&String| file.ends_with(".mjs") && HOSTS.iter().any(|dir| file.starts_with(dir));
    let read = |file: &String| Some((file.clone(), std::fs::read_to_string(root.join(file)).ok()?));
    files.iter().filter(script).filter_map(read)
}

/// Whether `line` of a script is more than a comment.
pub(super) fn is_code(line: &str) -> bool {
    !line.trim_start().starts_with("//") && !line.trim_start().starts_with('*')
}

/// Each line of a host's script that does what none may.
fn refused(file: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, line) in text.lines().enumerate().filter(|(_, line)| is_code(line)) {
        let mut refuse = |why: &str| found.push(format!("{file}:{}: {why}", at + 1));
        if resolves_what_was_asked(line) {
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

/// Whether `line` resolves a request's own path against an address: `new URL(req.url, base)`.
fn resolves_what_was_asked(line: &str) -> bool {
    line.split("new URL(").skip(1).any(|given| {
        let first = given.split([',', ')']).next().unwrap_or_default();
        first.contains(".url") && given.get(first.len()..).is_some_and(|rest| rest.starts_with(','))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_visitors_path_resolved_against_the_apps_address() {
        let was = "  const url = new URL(req.url, `${proto}://${host}`);";
        let found = refused("bins/agent/src/functions.mjs", &format!("// new URL(req.url, base)\n{was}"));
        assert!(found.len() == 1 && found[0].starts_with("bins/agent/src/functions.mjs:2: "), "{found:?}");
        let was = "    const request = new Request(new URL(req.url, origin), init);";
        assert_eq!(refused("a.mjs", was).len(), 1);
        for fine in [
            "const url = new URL(request.url);",
            "return new Request(`${proto}://${host}${req.url}`, { method: req.method });",
            "names.map((name) => new URL(name, base))",
            "new URL('./helpers.mjs', import.meta.url)",
        ] {
            assert_eq!(refused("a.mjs", fine), Vec::<String>::new(), "{fine}");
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
        for fine in ["pipeline(answer, res, () => undefined);", " * where `.pipe(` leaves an error", "// a.pipe(b)"] {
            assert_eq!(refused("a.mjs", fine), Vec::<String>::new(), "{fine}");
        }
    }
}
