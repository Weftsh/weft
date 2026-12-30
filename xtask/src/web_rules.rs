//! The dashboard's own rules (decision 0042), checked without compiling: its pages use `web/ui`'s controls, never
//! raw ones (so every control has the UI SDK's focus, keyboard and agent behaviour), and reach the API only
//! through `web/sdk` (so they can call nothing the contract, and so the CLI and MCP, lack). The UI SDK itself is
//! imported by `web/ui` alone, so it is one version behind one look. And the address a page was opened at is read in
//! one place, which returns what it knows or nothing: a link is written by whoever sends it, and one drew its own
//! words as Weft's notice.
//!
//! And the look at the live site (`web/site/tests/live.mjs`) knows every read the dashboard's first page starts, each
//! of which is refused to somebody signed out: it runs only after the merge, where a read it did not know made it red.

use std::path::Path;

use crate::scan::strip_ts_comments;

/// What a dashboard page may not contain, and what to use instead.
const DASHBOARD_FORBIDDEN: [(&str, &str); 10] = [
    ("<button", "use `Button` from @weft/ui"),
    ("<input", "use `TextField` (or another control) from @weft/ui"),
    ("<select", "use a control from @weft/ui"),
    ("<textarea", "use a control from @weft/ui"),
    ("<dialog", "use `Confirm` from @weft/ui"),
    ("fetch(", "call the API with `call` from @weft/sdk"),
    ("/v1/", "call the API with `call` from @weft/sdk (sign-in and sign-out paths are in it too)"),
    (
        ".toISOString(",
        "use `iso` from when.ts: toISOString throws for a time no Date holds, and the page draws nothing",
    ),
    (
        "decodeURIComponent(",
        "read it with `decoded` from @weft/sdk: the browser's own throws on what is no encoding, and takes the page \
         with it",
    ),
    ("@ui-sdk/", "import controls from @weft/ui, which alone wraps the UI SDK"),
];

/// How a page would read its own address, or a link's.
const READS_THE_ADDRESS: [&str; 5] =
    ["useSearchParams", "URLSearchParams(", ".searchParams", "location.search", "location.hash"];

/// Where it is read and checked, and where links are written.
const ADDRESS_HOMES: [&str; 3] =
    ["web/dashboard/src/asked.ts", "web/dashboard/src/use-asked.ts", "web/dashboard/src/links.ts"];

/// Where a time is written, the one place that may call `toISOString`.
const WHEN: &str = "web/dashboard/src/when.ts";

const PAGES: [&str; 2] = ["web/dashboard/app/", "web/dashboard/src/"];

/// Where the first page's reads are started, where those the look takes a 401 for are listed, and each read's address.
const PRELOAD: &str = "web/dashboard/src/preload.ts";
const LIVE: &str = "web/site/tests/live.mjs";
const ROUTES: [&str; 3] = [
    "web/sdk/src/operations.ts",
    "web/sdk/src/marketplace-operations.ts",
    "web/sdk/src/webhook-operations.ts",
];

/// The sign-in check, which every page makes beside its own reads.
const WHO: &str = "/v1/me";

pub(crate) fn violations(root: &Path, files: &[String]) -> Vec<String> {
    let mut found = pages(root, files);
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    found.extend(signed_out_reads(&read(PRELOAD), &read(LIVE), &ROUTES.map(read).concat()));
    found
}

/// What the first page reads and the look does not expect, or the other way round. A place that cannot be read is
/// said too: nothing compared is not nothing wrong.
fn signed_out_reads(preload: &str, live: &str, routes: &str) -> Vec<String> {
    let started = match first_page_reads(&strip_ts_comments(preload), routes) {
        Ok(started) => started,
        Err(why) => return vec![format!("{PRELOAD}: {why}, so {LIVE} cannot be held to it")],
    };
    let live = strip_ts_comments(live);
    let listed = match listed_reads(&live) {
        Ok(listed) => listed,
        Err(why) => return vec![format!("{LIVE}: {why}, so it cannot be held to {PRELOAD}")],
    };
    let missing = started.iter().filter(|path| !listed.contains(path)).map(|path| {
        format!(
            "{LIVE}: `SIGNED_OUT` lacks `{path}`, which the dashboard's first page reads (`preloadFor` in {PRELOAD}): \
             add it, or the look at the live site is red after the merge"
        )
    });
    let left = listed.iter().filter(|path| !started.contains(path)).map(|path| {
        format!(
            "{LIVE}: `SIGNED_OUT` has `{path}`, which the dashboard's first page does not read (`preloadFor` in \
             {PRELOAD}): take it out, or the look at the live site lets a wrong 401 by"
        )
    });
    missing.chain(left).collect()
}

/// The addresses in the look's list, which holds them and nothing else.
fn listed_reads(live: &str) -> Result<Vec<&str>, String> {
    let list = between(live, "const SIGNED_OUT = [", "];").ok_or("no `const SIGNED_OUT = [...];`")?;
    let entries = list.split(',').map(str::trim).filter(|entry| !entry.is_empty());
    let addresses = entries.map(|entry| {
        let path = entry.strip_prefix('"').and_then(|rest| rest.strip_suffix('"'));
        path.filter(|path| !path.contains('"'))
            .ok_or_else(|| format!("`{entry}` in `SIGNED_OUT` is no address"))
    });
    addresses.collect()
}

/// The address of each read `preloadFor` starts for `/`, and of the sign-in check. What stands before its switch and
/// after it runs for every page, so for `/` too. Prettier's layout says where the switch and the function end.
fn first_page_reads<'a>(preload: &str, routes: &'a str) -> Result<Vec<&'a str>, String> {
    let (before, case, after) = between(preload, "function preloadFor(url: URL): void {", "\n}")
        .and_then(|body| body.split_once("switch (url.pathname) {"))
        .and_then(|(before, rest)| Some((before, rest.split_once("\n  }")?)))
        .and_then(|(before, (cases, after))| Some((before, between(cases, "case \"/\":", "break;")?, after)))
        .ok_or("no `case \"/\":` that ends in `break;` in the `switch (url.pathname)` of `preloadFor(url: URL): void`")?;
    let mut reads = vec![WHO];
    let statements = [before, case, after].into_iter().flat_map(|part| part.split(';')).map(str::trim);
    for statement in statements.filter(|statement| !statement.is_empty()) {
        // The code of a part of the page is no read of the API, nor is what the address asks for.
        let code = statement.strip_suffix(".preload()");
        if statement == "const asked = askedAt(url)"
            || code.is_some_and(|part| part.chars().all(char::is_alphanumeric))
        {
            continue;
        }
        // One call and no more: its only `)` is its last character.
        let id = statement
            .strip_prefix("preload(\"")
            .filter(|rest| rest.split_once(')').is_some_and(|(_, left)| left.is_empty()))
            .and_then(|rest| rest.split_once('"'))
            .map(|(id, _)| id)
            .ok_or_else(|| {
                format!("`{statement}`, for `/` in `preloadFor`, is no plain `preload(\"...\", ...)`")
            })?;
        let path = between(routes, &format!("\"{id}\": \"GET "), "\"")
            .and_then(|route| route.split(' ').next())
            .ok_or_else(|| format!("`{id}`, read for `/`, has no GET address in {}", ROUTES.join(", ")))?;
        reads.push(path);
    }
    Ok(reads)
}

/// What stands between the first `from` and the next `to` after it.
fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    text.split_once(from)?.1.split_once(to).map(|(inside, _)| inside)
}

fn pages(root: &Path, files: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for file in files {
        let page = PAGES.iter().any(|dir| file.starts_with(dir)) && is_code(file);
        let elsewhere_in_web = file.starts_with("web/") && !file.starts_with("web/ui/") && !page;
        if !page && !(elsewhere_in_web && (is_code(file) || file.ends_with("package.json"))) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        for (number, code) in strip_ts_comments(&text).lines().enumerate() {
            // Outside the dashboard's pages, only the UI SDK's import is refused (the last rule).
            let rules = if page { &DASHBOARD_FORBIDDEN[..] } else { &DASHBOARD_FORBIDDEN[9..] };
            let refused =
                |needle: &str| !(file == WHEN && needle == ".toISOString(") && appears(code, needle);
            for (needle, instead) in rules.iter().filter(|(needle, _)| refused(needle)) {
                found.push(format!("{file}:{}: `{needle}`: {instead} (decision 0042)", number + 1));
            }
            let reads_it = page && !file.ends_with(".test.ts") && !ADDRESS_HOMES.contains(&file.as_str());
            for needle in READS_THE_ADDRESS.iter().filter(|needle| reads_it && appears(code, needle)) {
                found.push(format!(
                    "{file}:{}: `{needle}`: a link's words are its sender's; read the address with `useAsked` \
                     (web/dashboard/src/asked.ts), which returns a value it has checked (decision 0042)",
                    number + 1
                ));
            }
        }
    }
    found
}

/// Whether `needle` is in `code`; a name (`fetch(`) only as a word of its own, so `router.prefetch(`, Next's,
/// is not a request while `window.fetch(` is.
fn appears(code: &str, needle: &str) -> bool {
    let named = needle.starts_with(|c: char| c.is_ascii_alphabetic());
    code.match_indices(needle).any(|(at, _)| {
        let part_of_a_longer_name = code.get(..at).is_some_and(|before| {
            before.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        });
        !named || !part_of_a_longer_name
    })
}

fn is_code(file: &str) -> bool {
    [".ts", ".tsx", ".mjs", ".js"].iter().any(|ext| file.ends_with(ext))
}

#[cfg(test)]
#[path = "web_rules_tests.rs"]
mod tests;
