use weft_domain::base64url;

use super::*;
use crate::OPERATIONS;
use crate::keyless_mcp::KEYLESS_TOOLS;
use crate::mcp_skills::tests::sha256;

/// Everything of a page that is in more than one of them, and each one's own script.
const STYLE: &str = include_str!("mcp_apps/page.css");
const BRIDGE: &str = include_str!("mcp_apps/bridge.js");

fn pages() -> impl Iterator<Item = &'static Page> {
    on(Surface::Keyless).chain(on(Surface::Http))
}

/// `text`'s SHA-256 as a policy names it.
fn sum(text: &str) -> String {
    let hex = sha256(text);
    let bytes: Vec<u8> =
        (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()).collect();
    let spelt = base64url::encode(&bytes).replace('-', "+").replace('_', "/");
    format!("'sha256-{spelt}='")
}

/// What stands between each `<name>` and `</name>` of `html`.
fn inside<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    html.split(open.as_str()).skip(1).map(|rest| rest.split(close.as_str()).next().unwrap()).collect()
}

/// The chat that shows a page may hold it to nothing, so the page holds itself: it runs its own two scripts and no other,
/// by their sums, and reaches nowhere.
#[test]
fn a_page_runs_its_own_scripts_alone_and_reaches_nowhere() {
    for page in pages() {
        let policy = page.html.split("content=\"default-src").nth(1).unwrap().split("\">").next().unwrap();
        let scripts = inside(page.html, "script");
        assert_eq!(scripts.len(), 2, "{}", page.uri);
        assert_eq!((scripts[0], inside(page.html, "style")), (BRIDGE, vec![STYLE]), "{}", page.uri);
        let expected = format!(
            " 'none'; style-src {}; script-src {} {}; connect-src 'none'; form-action 'none'; base-uri 'none'",
            sum(STYLE),
            sum(BRIDGE),
            sum(scripts[1])
        );
        assert_eq!(policy, expected, "{}: write the new sums in this file", page.uri);
        assert_eq!(page.html.matches("<script").count(), 2, "{}", page.uri);
        assert!(!page.html.contains(" style="), "{}: its own policy would drop it", page.uri);
    }
}

/// What a tool answered goes on a page as text: nothing in a page's script can make it anything else, or send it on.
#[test]
fn no_page_has_a_way_to_make_markup_of_words_or_to_send_them_anywhere() {
    for page in pages() {
        for way in [
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "document.write",
            "DOMParser",
            "createContextualFragment",
            "setHTML",
            "srcdoc",
            "setAttribute",
            "eval(",
            "Function(",
            "import(",
            "fetch(",
            "XMLHttpRequest",
            "WebSocket",
            "EventSource",
            "sendBeacon",
            "new Image",
            ".href",
            ".src",
            "window.open",
            "location",
            "localStorage",
            "document.cookie",
            "http:",
            "https:",
            "//weft",
            "<a ",
            "<img",
            "<link",
            "onclick",
            "onerror",
        ] {
            assert!(!page.html.contains(way), "{} has {way}", page.uri);
        }
        assert_eq!(
            page.html.matches("postMessage(").count(),
            1,
            "{}: to the chat that shows it alone",
            page.uri
        );
        assert!(page.html.contains("event.source !== host"), "{}: it hears that chat alone", page.uri);
    }
}

#[test]
fn each_page_draws_tools_of_its_own_surface_and_calls_one_of_them() {
    for page in on(Surface::Http) {
        for tool in page.draws {
            assert!(OPERATIONS.iter().any(|op| op.mcp_tool == *tool), "{} draws {tool}", page.uri);
        }
    }
    for page in on(Surface::Keyless) {
        for tool in page.draws {
            assert!(KEYLESS_TOOLS.iter().any(|known| known.name == *tool), "{} draws {tool}", page.uri);
        }
    }
    for page in pages() {
        let called = page.html.split("page.start({\n  tool: \"").nth(1).unwrap().split('"').next().unwrap();
        assert!(page.draws.contains(&called), "{} calls {called}", page.uri);
        // A page's own button never does what a person should be asked about first.
        let changes = OPERATIONS.iter().any(|op| op.mcp_tool == called && op.effect.does.as_str() != "reads");
        assert!(!changes, "{} calls {called}", page.uri);
    }
}

/// A field of a form is an input of the tool it calls, so what a person fills in is what the tool is given.
#[test]
fn each_field_is_one_its_tool_takes() {
    for page in pages() {
        let called = page.html.split("page.start({\n  tool: \"").nth(1).unwrap().split('"').next().unwrap();
        let operation = OPERATIONS.iter().find(|op| op.mcp_tool == called).map(|op| op.inputs);
        let keyless = KEYLESS_TOOLS.iter().find(|tool| tool.name == called).map(|tool| tool.inputs);
        let inputs: Vec<&str> = match (operation, keyless) {
            (Some(inputs), _) => inputs.iter().map(|input| input.name).collect(),
            (None, Some(inputs)) => inputs.iter().map(|input| input.name).collect(),
            (None, None) => panic!("{called}"),
        };
        for field in page.html.split(" name=\"").skip(1).map(|rest| rest.split('"').next().unwrap()) {
            assert!(
                field == "viewport" || inputs.contains(&field),
                "{}: {called} takes no {field}",
                page.uri
            );
        }
    }
}

/// Weft's own colours, and a page a phone can read.
#[test]
fn each_page_looks_like_wefts() {
    for page in pages() {
        assert!(page.html.starts_with("<!DOCTYPE html>\n<html lang=\"en\">"), "{}", page.uri);
        assert!(page.html.contains("width=device-width, initial-scale=1"), "{}", page.uri);
        assert!(page.html.contains("<h1>") && page.html.contains("aria-live=\"polite\""), "{}", page.uri);
        for button in page.html.split("<button").skip(1) {
            assert!(
                button.starts_with(" type=\"button\">"),
                "{}: one that sends a form sends none here",
                page.uri
            );
        }
    }
    for colour in ["#f4f1ea", "#fbf9f4", "#1f1e1b", "#c96442"] {
        assert!(STYLE.contains(colour), "{colour}");
    }
}
