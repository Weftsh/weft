use std::collections::BTreeMap;

use super::{is_open, problems, speaks};

/// The problems one file has, each as `line: why`, with nothing in the marketplace open.
fn in_file(file: &str, source: &str) -> Vec<String> {
    of(&[(file, source)], false)
}

fn of(files: &[(&str, &str)], open: bool) -> Vec<String> {
    let sources: BTreeMap<String, String> =
        files.iter().map(|(file, source)| ((*file).to_owned(), (*source).to_owned())).collect();
    let first = files.first().map_or("", |(file, _)| *file);
    let told =
        |problem: String| problem.strip_prefix(&format!("{first}:")).map(str::to_owned).unwrap_or(problem);
    problems(&sources, open).into_iter().map(told).collect()
}

const HYGIENE: &str = "web/site/src/content-hygiene.ts";
const STARTER: &str = "web/site/src/content-starter.ts";
const MARKETPLACE: &str = "web/site/src/content-marketplace.ts";
const DOCKERFILE: &str = "web/site/src/pages/tools/nextjs-dockerfile.astro";

#[track_caller]
fn refuses(file: &str, line: &str, why: &str) {
    let found = in_file(file, line);
    assert!(
        found.iter().any(|problem| problem.starts_with("1: ") && problem.contains(why)),
        "{line}: {found:?}"
    );
}

#[track_caller]
fn allows(file: &str, source: &str) {
    assert_eq!(in_file(file, source), Vec::<String>::new(), "{source}");
}

#[test]
fn refuses_each_empty_word_that_was_on_a_page() {
    for (file, line, word) in [
        (HYGIENE, r#"  headline: "Patch status and host posture on servers you own.","#, "posture"),
        (HYGIENE, r#"    "Weft gives clean visibility into basic host hygiene.","#, "clean visibility"),
        (
            HYGIENE,
            r#"    "Fresh reports (within two hours) enrich servers.list, so every surface that lists servers can show posture at a glance.","#,
            "enrich",
        ),
        (HYGIENE, r#"    "so every surface that lists servers can show it at a glance.","#, "at a glance"),
        (STARTER, r#"  headline: "Ship a web app, API and worker on Weft from day one.","#, "from day one"),
        (STARTER, r#"  gatesLead: "The same ergonomics Weft uses: declared boundaries.","#, "ergonomics"),
        (
            "web/site/src/pages/starter.astro",
            "A pre-wired GitHub Actions workflow (<code>x</code>) deploys to Weft",
            "pre-wired",
        ),
        (MARKETPLACE, r#"  title: "Marketplace: curated apps on your servers · Weft","#, "curated"),
    ] {
        refuses(file, line, &format!("\"{word}\" says nothing"));
    }
}

#[test]
fn finds_a_phrase_that_goes_over_a_line_but_not_one_made_of_two_strings() {
    let found = in_file("web/site/src/pages/starter.astro", "<p>\n  Ship all three from day\n  one.\n</p>");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found.iter().all(|problem| problem.starts_with("2: ")), "{found:?}");
    allows(STARTER, r#"const words = ["from day", "one"];"#);
}

#[test]
fn leaves_code_and_comments_their_own_words() {
    allows(HYGIENE, "// The posture card — see decision 0211, POST /v1/agent/hygiene.\nconst posture = 1;");
    allows(
        "web/site/src/pages/x.astro",
        "---\n// curated — by hand\n---\n{/* pre-wired — decision 0211 */}\n<p>Yes</p>",
    );
    allows("web/site/src/scripts/x.ts", "const list = `${posture /* — */}`;");
    allows(
        "bins/control-plane/src/http/tools/x.rs",
        "/// — decision 0064\nfn f<'a>(c: &'a str) -> bool { c.contains('\"') }\n#[cfg(test)]\nmod tests { const X: &str = \"—\"; }",
    );
}

#[test]
fn reads_a_tools_answer_below_a_test_item() {
    let text = "#[cfg(test)]\nfn early() -> &'static str {\n    \"One \u{2014} two\"\n}\n\n\
                fn answer() -> &'static str {\n    \"One \u{2014} two\"\n}\n";
    let found = in_file("bins/control-plane/src/http/tools/x.rs", text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found.iter().all(|problem| problem.starts_with("7: ")), "{found:?}");
}

/// A line that starts with `//` inside a string is words, not a comment, also when the string closes on it.
#[test]
fn reads_a_line_of_a_string_that_looks_like_a_comment() {
    let text = "const A: &str = r#\"\n// one \u{2014} two\n\"#;\nconst B: &str = r#\"x\n// one \u{2014} two\"#;\n\
                // said \u{2014} so\nconst C: &str = \"One \u{2014} two\";\n";
    let found = in_file("bins/control-plane/src/http/tools/x.rs", text);
    let lines: Vec<_> = found.iter().filter_map(|problem| problem.split(": ").next()).collect();
    assert_eq!(lines, ["2", "5", "7"], "{found:?}");
}

/// A quote nobody closes in a comment, and a character that is a quote, open no string: what comes after is still read.
#[test]
fn reads_on_after_a_quote_that_opens_nothing() {
    for before in ["// don't", "/* say \" */", "/* it's */", "const Q: u8 = b'\"';", "const C: char = '\"';"]
    {
        let after = format!("{before}\nconst X: &str = \"One — two\";");
        let found = in_file("bins/control-plane/src/http/tools/x.rs", &after);
        assert_eq!(found.len(), 1, "{before}: {found:?}");
        assert!(found.iter().all(|problem| problem.starts_with("2: ")), "{before}: {found:?}");
    }
    for before in ["// don't", "/* say \" */", "/* it's */", "const q = '\"';"] {
        let found = in_file(HYGIENE, &format!("{before}\nconst x = \"One — two\";"));
        assert_eq!(found.len(), 1, "{before}: {found:?}");
    }
}

#[test]
fn refuses_each_em_dash_that_was_in_copy() {
    refuses(
        "web/site/src/scripts/domain-check.ts",
        "      ? `${advice.domain} is a zone apex — use an A/AAAA record.`",
        "an em dash",
    );
    refuses(HYGIENE, r#"      body: "Zero host subprocesses — file reads alone.","#, "an em dash");
    refuses(
        "web/site/src/pages/index.astro",
        "    — seven read-only host probes on servers you own.",
        "an em dash",
    );
    refuses(
        "bins/control-plane/src/http/tools/vps_calc.rs",
        r#"        Database::None => (0.0, "No managed database — apps use their own.".to_owned()),"#,
        "an em dash",
    );
}

#[test]
fn refuses_a_decisions_number_on_a_page_and_in_a_tools_answer() {
    refuses(
        "web/site/src/pages/tools/domain-check.astro",
        "      connects to your host, advice only (decision 0211).",
        "a decision's number",
    );
    refuses(
        "bins/control-plane/src/http/tools/domain_advice.rs",
        r#"        https: "This tool never connects to your host (decision 0111 / 0211).","#,
        "a decision's number",
    );
    allows(HYGIENE, r#"const a = "Your decision: 4 servers";"#);
}

#[test]
fn refuses_an_api_route_shown_to_people_but_where_the_routes_are_the_thing_said() {
    let line = r#"    status.textContent = "Updated from POST /api/tools/domain-check";"#;
    refuses("web/site/src/scripts/domain-check.ts", line, "an API route");
    refuses(HYGIENE, r#"      title: "POST /v1/agent/hygiene","#, "an API route");
    allows("web/site/src/content-tools.ts", r#"    api: "POST /api/tools/domain-check","#);
    allows(
        "web/site/src/scripts/domain-check.ts",
        r#"fetch("/api/tools/domain-check", { method: "POST" });"#,
    );
}

#[test]
fn refuses_to_offer_an_app_while_the_marketplace_is_closed() {
    let title = r#"  finalTitle: "Provision on your own servers","#;
    let badge = r#"  recommended: "Recommended","#;
    refuses(MARKETPLACE, title, "\"Provision\" while no app");
    refuses(MARKETPLACE, badge, "\"Recommended\" while no app");
    assert_eq!(of(&[(MARKETPLACE, title), ("web/site/src/content.ts", badge)], true), Vec::<String>::new());
    allows("web/site/src/content.ts", badge);
}

#[test]
fn reads_from_the_catalog_whether_anything_is_open() {
    assert!(!is_open(r#"{"apps":[{"id":"neon","status":"coming_soon","recommended":true}]}"#));
    assert!(is_open(
        r#"{"apps":[{"id":"neon","status":"coming_soon"},{"id":"valkey","status":"available"}]}"#
    ));
}

/// Each was in the markup of a page's terminal, over lines the command does not print: seven ticked field names under
/// `weft servers list`, ports and footprints under a command that answers "coming soon", an answer without its total.
#[test]
fn refuses_a_terminal_written_into_a_page() {
    let page = "web/site/src/components/HygieneProbe.astro";
    let why = "a terminal written by hand";
    refuses(page, "      $ weft servers list", why);
    refuses(page, "      <span>$ {provision}</span>", why);
    refuses(page, "            <span>$ curl -s https://weft.sh/api/tools/vps-size \\</span>", why);
    refuses(page, "      <Transcript title={title} captured={`$ ${app.provision}`} />", why);
    allows(page, "<p>From $5 a month, {price} $ in all, and `${name}` $ 24</p>");
    allows(page, "      <Transcript title={HYGIENE.terminalTitle} captured={servers} />");
    allows(STARTER, "  code: `$ weft login\n$ weft deploy web`,");
}

#[test]
fn refuses_a_tag_run_into_the_line_before() {
    let lead = "    <p class=\"lead\">\n      Generate a multi-stage Dockerfile that listens on Weft's\n      <code>PORT</code>.";
    let found = in_file(DOCKERFILE, lead);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found.iter().all(|problem| problem.starts_with("3: the space before this <code> is lost")),
        "{found:?}"
    );
    let savings =
        "        <span id=\"savings-monthly\">$0</span> saved / month\n        <span class=\"savings-meta\">";
    assert_eq!(in_file("web/site/src/pages/tools/vercel-calculator.astro", savings).len(), 1);
}

#[test]
fn allows_a_tag_after_a_kept_space_a_tag_or_code() {
    allows(DOCKERFILE, "      listens on Weft's{\" \"}\n      <code>PORT</code>.");
    allows(DOCKERFILE, "<label>\n  <span>Node</span>\n  <select>\n</label>");
    allows(DOCKERFILE, "{plan.badge ?\n  <span>{plan.badge}</span> :\n  <span>None</span>}");
}

/// The marketplace's page carries its catalogue as one self-closed tag: all that came after it went unread as script.
#[test]
fn reads_on_after_a_script_that_closes_itself() {
    let page = "---\nconst jsonLd = {};\n---\n<script type=\"application/ld+json\" \
                set:html={JSON.stringify(jsonLd).replace(/</g, \"\\\\u003c\")} />\n<p>Curated apps</p>\n\
                <script>const curated = 1;</script>\n";
    let found = of(&[("web/site/src/pages/marketplace.astro", page)], false);
    assert_eq!(found, ["5: \"curated\" says nothing a reader can check: say what Weft does"]);
}

#[test]
fn refuses_two_pages_that_close_with_the_same_words() {
    let same = "  <FinalCta title=\"Ship on servers you own\" note={NO_CARD} />";
    let found = of(&[("web/site/src/pages/a.astro", same), ("web/site/src/pages/b.astro", same)], false);
    let said = "web/site/src/pages/a.astro, web/site/src/pages/b.astro: every page closes with its own words, and \
                these say \"Ship on servers you own\" alike";
    assert_eq!(found, [said]);
    let named = "<FinalCta title={HOME.final} note={NO_CARD} />";
    assert_eq!(
        of(&[("web/site/src/pages/a.astro", named), ("web/site/src/pages/b.astro", named)], false).len(),
        1
    );
    assert_eq!(
        of(&[("web/site/src/pages/a.astro", named), ("web/site/src/pages/b.astro", same)], false).len(),
        0
    );
}

/// A cron tool's test asks about `GET /health`, which no page shows.
#[test]
fn reads_the_pages_the_copy_and_the_answers_and_no_test() {
    for file in [HYGIENE, "web/site/src/pages/starter.astro", "bins/control-plane/src/http/tools/vps_size.rs"]
    {
        assert!(speaks(file), "{file}");
    }
    for file in [
        "web/site/src/tools/cron-healthcheck/cron.test.ts",
        "bins/control-plane/src/http/tools/domain_advice_tests.rs",
        "web/site/src/data/marketplace-catalog.json",
        "web/dashboard/src/session.tsx",
    ] {
        assert!(!speaks(file), "{file}");
    }
}
