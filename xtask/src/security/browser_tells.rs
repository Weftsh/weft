//! What a browser tells hosts that are not ours. Two holes, each a line of ours that made it say too much:
//!
//! - the agent skill told agents to send a preview's bypass token in Playwright's `extraHTTPHeaders`, which go with
//!   every request a page makes, to every host it loads from (decision 0009, changed 21 December 2026);
//! - weft.sh's domain checker kept the domain a visitor typed in the page's query and in an element's attributes, both
//!   of which PostHog sends with its events, on a site that says it never does (decision 0211).

use std::path::Path;

/// Playwright's options that add a header to every request of a page.
const EVERY_REQUEST: [&str; 2] = ["extraHTTPHeaders", "setExtraHTTPHeaders"];

/// What starts PostHog must say to keep what a visitor typed to the page.
const HELD: [&str; 3] =
    ["before_send:", "disable_capture_url_hashes: true", "mask_all_element_attributes: true"];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| said_to_people(file) || in_a_page(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if said_to_people(file) {
            problems.extend(token_to_every_host(file, &text));
        }
        if in_a_page(file) {
            problems.extend(posthog_told_all(file, &text));
            problems.extend(answer_in_an_attribute(file, &text));
        }
    }
    problems
}

/// What people and agents read of how to use Weft. Decisions are history, and name what was once advised.
fn said_to_people(file: &str) -> bool {
    file.starts_with("skills/")
        || file == "README.md"
        || (file.starts_with("docs/") && file.ends_with(".md") && file.matches('/').count() == 1)
        || (file.starts_with("web/") && file.contains("/src/"))
        || (file.starts_with("bins/cli/src/") && !file.ends_with("tests.rs"))
}

fn in_a_page(file: &str) -> bool {
    let code = [".ts", ".tsx", ".js", ".mjs", ".astro"].iter().any(|kind| file.ends_with(kind));
    file.starts_with("web/") && code && !file.contains(".test.") && !file.contains("/tests/")
}

fn token_to_every_host(file: &str, text: &str) -> Vec<String> {
    let advises = |line: &str| {
        EVERY_REQUEST.iter().any(|name| line.contains(name)) && !line.to_ascii_lowercase().contains("never")
    };
    text.lines()
        .enumerate()
        .filter(|(_, line)| advises(line))
        .map(|(at, _)| {
            format!(
                "{file}:{}: a browser sends `extraHTTPHeaders` to every host a page loads from: have it keep the \
                 preview's cookie, from one request to the preview (decision 0009), or say on this line never to",
                at + 1
            )
        })
        .collect()
}

fn posthog_told_all(file: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (at, _) in text.match_indices("posthog.init(") {
        let call = text.get(at..).unwrap_or_default();
        let call = call.split_once("\n  });").map_or(call, |(call, _)| call);
        problems.extend(HELD.iter().filter(|held| !call.contains(*held)).map(|held| {
            format!(
                "{file}: `posthog.init` without `{held}`: PostHog would be sent what a visitor typed, from the page's \
                 address or an element's attributes (decision 0211)"
            )
        }));
    }
    problems
}

fn answer_in_an_attribute(file: &str, text: &str) -> Vec<String> {
    let keeps =
        |line: &str| line.split_once(".dataset.").is_some_and(|(_, set)| set.contains("= JSON.stringify("));
    text.lines()
        .enumerate()
        .filter(|(_, line)| keeps(line))
        .map(|(at, _)| {
            format!(
                "{file}:{}: a script's own state goes in a variable, not a `data-` attribute, which analytics records \
                 with a click (decision 0211)",
                at + 1
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The skill's own words until 21 December 2026.
    const SKILL: &str =
        "   so keep it somewhere safe and never print it in a commit, an issue or a log. Send it in the
   `x-weft-protection-bypass` header (Playwright: `extraHTTPHeaders`), or once with
   `x-weft-set-bypass-cookie: true` so the browser keeps a cookie for the rest of the run.";

    /// `analytics.ts`'s call, until the same day.
    const STARTED: &str = r#"  posthog.init(POSTHOG_KEY, {
    api_host: POSTHOG_HOST,
    capture_pageview: true,
    person_profiles: "identified_only",
    capture_exceptions: true,
  });
  // before_send: said after the call, which is not saying it
"#;

    #[test]
    fn refuses_advice_to_send_a_token_to_every_host_a_page_loads_from() {
        assert_eq!(token_to_every_host("skills/weft/SKILL.md", SKILL).len(), 1);
        assert_eq!(
            token_to_every_host("docs/guide.md", "await page.setExtraHTTPHeaders({ token })").len(),
            1
        );
        let warned = "   Never put the token in Playwright's `extraHTTPHeaders`: the browser then sends it";
        assert_eq!(token_to_every_host("skills/weft/SKILL.md", warned), Vec::<String>::new());
        for read in ["skills/weft/SKILL.md", "docs/guide.md", "web/dashboard/src/bypass-tokens.tsx"] {
            assert!(said_to_people(read), "{read}");
        }
        assert!(!said_to_people("docs/decisions/0009-bypass-tokens.md"));
    }

    #[test]
    fn refuses_a_posthog_that_is_sent_whatever_a_page_holds() {
        assert_eq!(posthog_told_all("web/site/src/scripts/analytics.ts", STARTED).len(), HELD.len());
        let held = STARTED.replace(
            "    capture_exceptions: true,\n",
            "    disable_capture_url_hashes: true,\n    before_send: cut,\n    mask_all_element_attributes: true,\n",
        );
        assert_eq!(posthog_told_all("web/site/src/scripts/analytics.ts", &held), Vec::<String>::new());
    }

    #[test]
    fn refuses_a_visitor_s_answer_kept_in_an_attribute() {
        let kept = "    el.dataset.lastAdvice = JSON.stringify(advice);\n    status.dataset.tone = \"\";";
        assert_eq!(answer_in_an_attribute("web/site/src/scripts/domain-check.ts", kept).len(), 1);
    }
}
