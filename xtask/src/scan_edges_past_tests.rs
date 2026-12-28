//! Three checks as they read a script when each was blocked for a layout it passed over, word for word but for each
//! `pub(super)`, kept for the tests of `scan_edges_scripts.rs`: `tools_asked` of `affected_web_reads.rs` at 661609a8
//! (#1811), `asked` of the same file at de867f9e (#1823), and `servers` of `walk_areas.rs` at 565e076e (#1848).

use std::collections::BTreeSet;

/// The tools that `text` asks through `web/site/src/scripts/tool-answers.ts`: `vps-size` of
/// `answersOf<StackAnswer>("vps-size", …)`, the only way a script of the site may ask one (decision 0211).
pub(super) fn tools_asked(text: &str) -> impl Iterator<Item = &str> {
    text.split("answersOf<").skip(1).filter_map(|call| {
        let (_, asked) = call.split_once(">(")?;
        asked.trim_start().strip_prefix('"')?.split('"').next()
    })
}

/// What `code`, a script of the site's, asks the control plane: the paths behind `/api/`, and what is wrong with each
/// call that does not say its own. A script asks a tool through `ASKS_FOR_ALL` alone: `answersOf<Answer>("vps-size", …)`
/// (decision 0211).
pub(super) fn asked(code: &str) -> (Vec<String>, Vec<String>) {
    let (mut paths, mut unread) = (Vec::new(), Vec::new());
    for arguments in calls(code, "answersOf") {
        match one_string(arguments) {
            Some(tool) => paths.push(format!("tools/{tool}")),
            None => unread.push(
                "calls `answersOf`, and does not say which tool in double quotes, so nothing knows which code answers \
                 it: write the tool's name in the call"
                    .to_owned(),
            ),
        }
    }
    for arguments in calls(code, "fetch") {
        let Some(path) = ["\"/api/", "`/api/"].iter().find_map(|open| arguments.strip_prefix(open)) else {
            continue;
        };
        let path = path.split(|c: char| c.is_whitespace() || "\"'`?".contains(c)).next().unwrap_or_default();
        if path.contains("${") {
            unread.push(format!(
                "fetches `/api/{path}`, and does not say which path that is, so nothing knows which code answers it: \
                 write the path whole"
            ));
        } else {
            paths.push(path.to_owned());
        }
    }
    (paths, unread)
}

/// What stands behind the `(` of each call of `name` in `code`, its type arguments passed over. Nothing stands there
/// where those cannot be read, so the call is not taken for none.
fn calls<'a>(code: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    code.match_indices(name).filter_map(move |(at, _)| {
        let rest = code.get(at + name.len()..)?.trim_start();
        let opened = |rest: &'a str| rest.trim_start().strip_prefix('(').map(str::trim_start);
        if rest.starts_with('<') {
            Some(after_types(rest).and_then(opened).unwrap_or(""))
        } else {
            opened(rest)
        }
    })
}

/// What stands behind the type arguments `text` starts with. The `>` of a function's type (`() => Size`) closes none.
fn after_types(text: &str) -> Option<&str> {
    let (mut open, mut before) = (0_usize, ' ');
    for (at, c) in text.char_indices() {
        match c {
            '<' => open += 1,
            '>' if before != '=' => open = open.saturating_sub(1),
            _ => {}
        }
        if open == 0 {
            return text.get(at + 1..);
        }
        before = c;
    }
    None
}

/// The string in double quotes that is the whole first one of `arguments`.
fn one_string(arguments: &str) -> Option<&str> {
    let (string, rest) = arguments.strip_prefix('"')?.split_once('"')?;
    rest.trim_start().starts_with([',', ')']).then_some(string)
}

/// What is given a name in quotes and an address beside it: `{ name: "e", address: "127.0.0.47" }`, or `at:` as
/// `furnish` has it. One named as it runs is held by the guard in `tools/walk/team.mjs` alone.
pub(super) fn servers(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for object in text.split(['{', '}']) {
        let given = |key: &str| {
            object.split(',').find_map(|part| part.trim().strip_prefix(key)?.strip_prefix(':')).map(str::trim)
        };
        let name = given("name").and_then(|name| name.strip_prefix('"')?.strip_suffix('"'));
        if let Some(name) = name.filter(|_| given("address").or_else(|| given("at")).is_some()) {
            found.insert(name.to_owned());
        }
    }
    found
}
