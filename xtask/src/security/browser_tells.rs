//! What a browser tells hosts that are not ours. Two holes, each a line of ours that made it say too much:
//!
//! - the agent skill told agents to send a preview's bypass token in Playwright's `extraHTTPHeaders`, which go with
//!   every request a page makes, to every host it loads from (decision 0009, changed 21 December 2026);
//! - weft.sh's domain checker kept the domain a visitor typed in the page's query and in an element's attributes, both
//!   of which PostHog sends with its events, on a site that says it never does (decision 0211).

use std::path::Path;

use crate::affected::web_reads::calls;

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
    for given in calls(text, "posthog.init") {
        let call = said_in_call(given);
        problems.extend(HELD.iter().filter(|held| !call.contains(*held)).map(|held| {
            format!(
                "{file}: `posthog.init` without `{held}`: PostHog would be sent what a visitor typed, from the page's \
                 address or an element's attributes (decision 0211)"
            )
        }));
    }
    problems
}

/// What a call is given, `text` being what stands behind its `(`, to the parenthesis that ends it, without its comments
/// or what its strings say: an option named in either is not set.
fn said_in_call(text: &str) -> String {
    let (mut said, mut depth, mut rest) = (String::new(), 1usize, text);
    while let Some(first) = rest.chars().next() {
        let past = |end: &str| rest.find(end).map_or(rest.len(), |at| at + end.len());
        let taken = match first {
            '/' if rest.starts_with("//") => past("\n"),
            '/' if rest.starts_with("/*") => past("*/"),
            '"' | '\'' | '`' => string_end(rest, first),
            _ => {
                said.push(first);
                match first {
                    '(' => depth += 1,
                    ')' if depth <= 1 => break,
                    ')' => depth -= 1,
                    _ => {}
                }
                first.len_utf8()
            }
        };
        rest = rest.get(taken..).unwrap_or_default();
    }
    said
}

/// Where the string `text` starts with ends, a quote after a backslash being one of its own.
fn string_end(text: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, here) in text.char_indices().skip(1) {
        match here {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            _ if here == quote => return at + here.len_utf8(),
            _ => {}
        }
    }
    text.len()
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
    use crate::scan::in_every_layout;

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
    fn reads_the_call_itself_however_it_is_laid_out_and_not_what_is_said_beside_it() {
        let options = HELD.map(|held| held.replace("before_send:", "before_send: cut")).join(", ");
        let set = format!("posthog.init(KEY, {{ api_host: \"https://a.b/(\", {options} }});");
        let beside = [
            // One line, no indent and four spaces, each with the options after the call.
            format!("posthog.init(KEY, {{ api_host: HOST }});\nother({{ {options} }});\n  }});"),
            format!("posthog.init(KEY, {{\n  api_host: HOST,\n}});\nconst later = {{ {options} }};\n  }});"),
            format!("    posthog.init(KEY, {{\n      api_host: HOST,\n    }});\n    // {options}\n  }});"),
            // Inside it, and not set: commented out, or only the words of a string.
            format!("posthog.init(KEY, {{\n  // {options}\n}});"),
            format!("posthog.init(KEY, {{ /* {options} */ api_host: HOST }});"),
            format!("posthog.init(KEY, {{ api_host: '{options}' }});"),
            format!("posthog.init(KEY, {{ api_host: \"a\\\"{options}\" }});"),
        ];
        for call in beside {
            assert_eq!(posthog_told_all("web/site/src/a.ts", &call).len(), HELD.len(), "{call}");
        }
        for call in [&set, &format!("if (on) {{\n    {set}\n}}")] {
            assert_eq!(posthog_told_all("web/site/src/a.ts", call), Vec::<String>::new(), "{call}");
        }
    }

    #[test]
    fn sees_a_posthog_started_in_every_layout_and_not_one_only_named() {
        let told = |text: &str| posthog_told_all("web/site/src/a.ts", text).len();
        in_every_layout("posthog.init(KEY, { api_host: H })", "KEY", &[], |text| told(text) == HELD.len());
        let options = HELD.map(|held| held.replace("before_send:", "before_send: cut(all)")).join(", ");
        for quiet in [
            &format!("posthog.init<() => Config>(KEY, {{ api_host: at(\"/\"), {options} }});"),
            "if (posthog.initialized(KEY)) return;",
            "const start = posthog.init;\nstart(KEY);",
        ] {
            assert_eq!(told(quiet), 0, "{quiet}");
        }
    }

    #[test]
    fn refuses_a_visitor_s_answer_kept_in_an_attribute() {
        let kept = "    el.dataset.lastAdvice = JSON.stringify(advice);\n    status.dataset.tone = \"\";";
        assert_eq!(answer_in_an_attribute("web/site/src/scripts/domain-check.ts", kept).len(), 1);
    }
}
