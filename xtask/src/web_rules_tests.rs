use super::*;
use crate::scan::in_every_layout;
use crate::temp_folder::TempFolder;

fn scan(files: &[(&str, &str)]) -> Vec<String> {
    let root = TempFolder::new("web-rules");
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    pages(&root, &files.iter().map(|(path, _)| (*path).to_owned()).collect::<Vec<_>>())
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
    let in_a_comment = "// a <button> in a comment\nconst u = \"https://weft.sh\";\n";
    let found = scan(&[("web/dashboard/src/c.tsx", in_a_comment)]);
    assert!(found.is_empty(), "{found:?}");
    for (text, needle) in [
        ("const from = \"//weft.sh\"; await fetch(from);\n", "`fetch(`"),
        // A `/*` that opens no comment, with one after it that a reader could take for its end.
        ("<p>Put them in api/* or /*</p>\n<button>go</button>\n{/* the form */}\n", "<button"),
        ("const g = /[/*]/;\nawait fetch(\"/x\");\n/** Says so. */\n", "`fetch(`"),
        ("return <p>a // b <button onClick={go}>Go</button></p>;\n", "<button"),
        ("const said = <p>a // b</p>; await fetch(\"/x\");\n", "`fetch(`"),
    ] {
        let found = scan(&[("web/dashboard/src/f.tsx", text)]);
        assert!(matches!(found.as_slice(), [one] if one.contains(needle)), "{text}: {found:?}");
    }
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

#[test]
fn sees_what_a_page_may_not_hold_in_every_layout() {
    let no_types = [("type arguments", "the function takes none")];
    let by_a_name =
        [("by a name", "the rule goes by the address itself, which stands where the name is given")];
    for (piece, read, needle, passed_over) in [
        (r#"await fetch("https://x.test/y")"#, r#""https://x.test/y""#, "`fetch(`", &no_types[..]),
        (r#"decodeURIComponent("%20")"#, r#""%20""#, "`decodeURIComponent(`", &no_types[..]),
        (r#"new URLSearchParams("a=1")"#, r#""a=1""#, "`URLSearchParams(`", &no_types[..]),
        (r#"call("/v1/projects", {})"#, r#""/v1/projects""#, "`/v1/`", &by_a_name[..]),
        (
            r#"import { Button } from "@ui-sdk/react/button""#,
            r#""@ui-sdk/react/button""#,
            "`@ui-sdk/`",
            &by_a_name[..],
        ),
        (r#"<button id="x" />"#, r#""x""#, "`<button`", &[]),
        (r#"<input id="x" />"#, r#""x""#, "`<input`", &[]),
        (r#"<select id="x" />"#, r#""x""#, "`<select`", &[]),
        (r#"<textarea id="x" />"#, r#""x""#, "`<textarea`", &[]),
        (r#"<dialog id="x" />"#, r#""x""#, "`<dialog`", &[]),
    ] {
        in_every_layout(piece, read, passed_over, |text| {
            scan(&[("web/dashboard/src/f.tsx", text)]).iter().any(|found| found.contains(needle))
        });
    }
}

#[test]
fn sees_a_read_of_the_first_page_in_every_layout() {
    let refuses = "a line of the first page that is no plain `preload` is refused, so more is and not less";
    let texts = ["a page's word", "a page's word before a tag", "a page's word before a break"];
    let passed_over =
        [texts[0], texts[1], texts[2], "a page's word before brackets"].map(|text| (text, refuses));
    in_every_layout("preload(\"servers.list\", {})", "\"servers.list\"", &passed_over, |text| {
        // The look lacks its address, or the check says that it cannot read the line.
        !signed_out_reads(&FIRST_PAGE.replace("preload(\"servers.list\", {})", text), LOOK, ADDRESSES)
            .is_empty()
    });
}
