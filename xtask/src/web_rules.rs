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
        let path = between(routes, &format!("\"{id}\": [\"GET\", \""), "\"")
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
mod tests {
    use super::*;

    fn scan(files: &[(&str, &str)]) -> Vec<String> {
        static ROOTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let at = ROOTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("weft-web-rules-{}-{at}", std::process::id()));
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let found = pages(&root, &files.iter().map(|(path, _)| (*path).to_owned()).collect::<Vec<_>>());
        std::fs::remove_dir_all(root).unwrap();
        found
    }

    #[test]
    fn refuses_raw_controls_and_direct_api_calls_in_the_dashboards_pages() {
        let found = scan(&[
            ("web/dashboard/src/a.tsx", "return <button onClick={go}>Go</button>;\n"),
            ("web/dashboard/app/page.tsx", "await fetch(\"/v1/projects\");\n"),
            ("web/dashboard/src/b.tsx", "import { Button } from \"@ui-sdk/react/button\";\n"),
        ]);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found[0].starts_with("web/dashboard/src/a.tsx:1: `<button`"), "{found:?}");
        assert!(found.iter().any(|f| f.contains("`fetch(`")) && found.iter().any(|f| f.contains("`/v1/`")));
    }

    #[test]
    fn finds_a_request_by_its_name_alone_never_inside_a_longer_one() {
        let found = scan(&[
            ("web/dashboard/src/d.ts", "router.prefetch(page);\nconst refetch = () => go();\nrefetch();\n"),
            ("web/dashboard/src/e.ts", "window.fetch(url);\n"),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("web/dashboard/src/e.ts:1: `fetch(`"), "{found:?}");
    }

    #[test]
    fn reads_the_address_in_one_place_which_checks_it() {
        // As the projects page once read `?deleted=<any text>`, which it drew as Weft's own notice.
        let read = "  const query = new URLSearchParams(window.location.search);\n";
        let hook = "  const said = useSearchParams().get(\"said\");\n";
        let link = "  const said = new URL(link.href).searchParams.get(\"said\");\n";
        let found = scan(&[
            ("web/dashboard/src/projects-page.tsx", read),
            ("web/dashboard/src/team-page.tsx", hook),
            ("web/dashboard/src/preload.ts", link),
            ("web/dashboard/src/asked.ts", &format!("{read}{link}")),
            ("web/dashboard/src/use-asked.ts", hook),
            ("web/dashboard/src/links.ts", "  const query = new URLSearchParams({ name });\n"),
            ("web/dashboard/src/asked.test.ts", "  askedOf(new URLSearchParams(\"tab=logs\"));\n"),
            ("web/dashboard/src/f.ts", "const to = url.pathname + url.search;\n"),
        ]);
        let at = |file: &str| found.iter().filter(|f| f.starts_with(file)).count();
        assert_eq!(at("web/dashboard/src/projects-page.tsx:1:"), 2, "{found:?}");
        assert_eq!(at("web/dashboard/src/team-page.tsx:1:"), 1, "{found:?}");
        assert_eq!(at("web/dashboard/src/preload.ts:1:"), 1, "{found:?}");
        assert_eq!(found.len(), 4, "{found:?}");
    }

    #[test]
    fn refuses_decoding_that_throws_as_the_activity_page_did() {
        let found = scan(&[
            ("web/dashboard/src/f.ts", "if (placeholder) found[placeholder] = decodeURIComponent(value);\n"),
            ("web/dashboard/src/g.ts", "if (placeholder) found[placeholder] = decoded(value);\n"),
            ("web/sdk/src/decoded.ts", "return decodeURIComponent(text);\n"),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("web/dashboard/src/f.ts:1: `decodeURIComponent(`"), "{found:?}");
    }

    #[test]
    fn lets_web_ui_wrap_the_ui_sdk_and_nothing_else_import_it() {
        let found = scan(&[
            ("web/ui/src/button.tsx", "import { Button } from \"@ui-sdk/react/button\";\n<button />\n"),
            ("web/site/src/x.ts", "import { Dialog } from \"@ui-sdk/react/dialog\";\n"),
            ("web/dashboard/package.json", "{ \"dependencies\": { \"@ui-sdk/react\": \"1\" } }\n"),
            ("web/site/src/y.ts", "const button = \"<button>\"; fetch(\"/v1/x\");\n"),
        ]);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().all(|f| f.contains("@ui-sdk/")), "{found:?}");
    }

    #[test]
    fn refuses_a_time_written_where_one_no_date_holds_stops_the_page() {
        let line = "        dateTime={new Date(line.at).toISOString()}\n";
        let found = scan(&[("web/dashboard/src/logs.tsx", line), (WHEN, "return date.toISOString();\n")]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("web/dashboard/src/logs.tsx:1: `.toISOString(`"), "{found:?}");
    }

    #[test]
    fn reads_past_a_url_but_not_past_a_comment() {
        assert_eq!(strip_ts_comments("const a = \"https://x\"; // <button>"), "const a = \"https://x\"; ");
        let found = scan(&[(
            "web/dashboard/src/c.tsx",
            "// a <button> in a comment\nconst u = \"https://weft.sh\";\n",
        )]);
        assert!(found.is_empty(), "{found:?}");
        let found = scan(&[("web/dashboard/src/f.tsx", "const from = \"//weft.sh\"; await fetch(from);\n")]);
        assert!(matches!(found.as_slice(), [one] if one.contains("`fetch(`")), "{found:?}");
        // A `/*` that opens no comment, with one after it that a reader could take for its end.
        let in_a_page = "<p>Put them in api/* or /*</p>\n<button>go</button>\n{/* the form */}\n";
        let found = scan(&[("web/dashboard/src/g.tsx", in_a_page)]);
        assert!(matches!(found.as_slice(), [one] if one.contains("<button")), "{found:?}");
        let in_a_pattern = "const g = /[/*]/;\nawait fetch(\"/x\");\n/** Says so. */\n";
        let found = scan(&[("web/dashboard/src/h.ts", in_a_pattern)]);
        assert!(matches!(found.as_slice(), [one] if one.contains("`fetch(`")), "{found:?}");
    }

    /// The two places as they were at 9d832418, which merged with the look not knowing the second read.
    const FIRST_PAGE: &str = r#"export function preloadFor(url: URL): void {
  const asked = askedAt(url);
  switch (url.pathname) {
    case "/":
      preload("projects.list", {});
      preload("servers.list", {});
      break;
    case "/project/": {
      if (asked.name) project(asked.name, asked);
      break;
    }
    case "/team/":
      team(asked);
      break;
  }
}
"#;
    const LOOK: &str = r#"/** What the dashboard asks before it knows who is there: 401 is the right answer to somebody signed out. */
const SIGNED_OUT = ["/v1/me", "/v1/projects"];
"#;
    const ADDRESSES: &str = r#"  "projects.list": ["GET", "/v1/projects"],
  "jobs.list": ["GET", "/v1/jobs", "name"],
  "servers.connect": ["POST", "/v1/servers", "host", "user?", "port?", "keep_key?"],
  "servers.list": ["GET", "/v1/servers"],
"#;

    #[test]
    fn the_look_at_the_live_site_expects_every_read_the_first_page_starts() {
        let found = signed_out_reads(FIRST_PAGE, LOOK, ADDRESSES);
        assert!(
            matches!(found.as_slice(), [one] if one.starts_with(LIVE) && one.contains("lacks `/v1/servers`")),
            "{found:?}"
        );
        // The commit before, whose first page read the projects alone, and the fix.
        let before = FIRST_PAGE.replace("      preload(\"servers.list\", {});\n", "");
        assert_eq!(signed_out_reads(&before, LOOK, ADDRESSES), Vec::<String>::new());
        let fixed = LOOK.replace("projects\"", "projects\", \"/v1/servers\"");
        assert_eq!(signed_out_reads(FIRST_PAGE, &fixed, ADDRESSES), Vec::<String>::new());
    }

    #[test]
    fn the_look_at_the_live_site_expects_no_read_the_first_page_no_longer_starts() {
        let left = LOOK.replace("projects\"", "projects\", \"/v1/servers\", \"/v1/jobs\"");
        let found = signed_out_reads(FIRST_PAGE, &left, ADDRESSES);
        assert!(
            matches!(found.as_slice(), [one] if one.starts_with(LIVE) && one.contains("has `/v1/jobs`")),
            "{found:?}"
        );
    }

    #[test]
    fn a_first_page_or_a_list_that_cannot_be_read_is_said_and_never_passes() {
        let says = |preload: &str, live: &str, routes: &str, file: &str, what: &str| {
            let found = signed_out_reads(preload, live, routes);
            assert!(
                matches!(found.as_slice(), [one] if one.starts_with(file) && one.contains(what)),
                "{what}: {found:?}"
            );
        };
        says("", LOOK, ADDRESSES, PRELOAD, "no `case \"/\":`");
        says(&FIRST_PAGE.replace("\"/\":", "HOME:"), LOOK, ADDRESSES, PRELOAD, "no `case \"/\":`");
        says(FIRST_PAGE, "", ADDRESSES, LIVE, "no `const SIGNED_OUT");
        says(FIRST_PAGE, LOOK, "", PRELOAD, "`projects.list`, read for `/`, has no GET address");
        // Reads started somewhere this does not look.
        let elsewhere = FIRST_PAGE.replace("preload(\"servers.list\", {})", "home(asked)");
        says(&elsewhere, LOOK, ADDRESSES, PRELOAD, "`home(asked)`");
        // One after the switch, which is where a reader that stops at the case is blind.
        let last = "  if (url.pathname === \"/\") preload(\"jobs.list\", {});\n}\n";
        let after = FIRST_PAGE.replace("  }\n}\n", &format!("  }}\n{last}"));
        says(&after, LOOK, ADDRESSES, PRELOAD, "`if (url.pathname === \"/\") preload(");
        // A list with something in it that is no address, such as one that is commented out.
        let hidden = LOOK.replace("projects\"", "projects\", /* \"/v1/servers\" */");
        says(FIRST_PAGE, &hidden, ADDRESSES, LIVE, "`/* \"/v1/servers\" */`");
    }

    #[test]
    fn a_read_for_every_page_is_one_of_the_first_pages() {
        let read = "  preload(\"jobs.list\", {});\n";
        let above = FIRST_PAGE.replace("  switch (", &format!("{read}  switch ("));
        let below = FIRST_PAGE.replace("  }\n}\n", &format!("  }}\n{read}}}\n"));
        let look = LOOK.replace("projects\"", "projects\", \"/v1/servers\"");
        for preload in [above, below] {
            let found = signed_out_reads(&preload, &look, ADDRESSES);
            assert!(matches!(found.as_slice(), [one] if one.contains("lacks `/v1/jobs`")), "{found:?}");
        }
    }

    #[test]
    fn what_is_commented_out_is_neither_read_nor_listed() {
        let said = "      // preload(\"jobs.list\", {});\n      // It doesn't break; it reads on.\n";
        let preload = FIRST_PAGE.replace("    case \"/\":\n", &format!("    case \"/\":\n{said}"));
        let look = LOOK.replace("[\"/v1/me\"", "[\n  // \"/v1/jobs\",\n  \"/v1/servers\",\n  \"/v1/me\"");
        assert_eq!(signed_out_reads(&preload, &look, ADDRESSES), Vec::<String>::new());
    }
}
