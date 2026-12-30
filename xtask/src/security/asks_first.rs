//! What the dashboard takes away is asked about first: a `DELETE` of the API's is called from under `Confirm`, or from a
//! control that carries `data-agent-confirm`, which is all that keeps a browser agent off it (decision 0042). The
//! marketplace's card had a Delete, a Restore and a Link that each acted on one click, a browser agent's too.

use std::path::Path;

use crate::affected::web_reads::calls;
use crate::scan::strip_all_ts_comments;

/// Where the contract's routes are, generated: `"networks.delete": "DELETE /v1/networks/{network}",`.
const ROUTES: [&str; 2] = ["web/sdk/src/operations.ts", "web/sdk/src/marketplace-operations.ts"];

/// Operations that take away what was there with another method.
const ALSO: [&str; 1] = ["marketplace.restore"];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    let taking = taking(&ROUTES.map(read).concat());
    if let Some(blind) = blind(files, &taking) {
        return vec![blind];
    }
    let pages = files.iter().filter(|file| file.starts_with("web/dashboard/src/") && file.ends_with(".tsx"));
    pages.filter_map(|file| unasked(file, &read(file), &taking)).collect()
}

/// Routes written in a way this does not read would leave nothing to hold any page to, and every page would pass.
fn blind(files: &[String], taking: &[String]) -> Option<String> {
    let there = files.iter().any(|file| file == ROUTES[0]);
    (there && taking.len() == ALSO.len()).then(|| {
        format!(
            "{}: no `DELETE` route can be read in it, so no page is held to asking first: have `taking` in \
             xtask/src/security/asks_first.rs read routes as they are written now (decision 0042)",
            ROUTES[0]
        )
    })
}

/// The operations whose route is a `DELETE`, and `ALSO`.
fn taking(routes: &str) -> Vec<String> {
    let deletes = routes.lines().filter(|line| line.contains(": \"DELETE /"));
    let ids = deletes.filter_map(|line| line.trim().strip_prefix('"')?.split('"').next());
    ids.chain(ALSO).map(str::to_owned).collect()
}

/// What `text` takes away beyond the controls in it that ask first, or the call in it that does not say what it does.
fn unasked(file: &str, text: &str, taking: &[String]) -> Option<String> {
    let harmless = |arguments: &str| match operation(arguments) {
        Operation::Whole(id) => !taking.iter().any(|one| one == id),
        Operation::Elsewhere => !arguments.starts_with('/'),
        Operation::Unread => false,
    };
    // Most files take nothing away, in a comment or not, so few have their comments read out.
    if calls(text, "call").all(harmless) {
        return None;
    }
    let code = strip_all_ts_comments(text);
    let mut taken = Vec::new();
    for arguments in calls(&code, "call") {
        match operation(arguments) {
            Operation::Whole(id) if taking.iter().any(|one| one == id) => taken.push(id),
            Operation::Whole(_) | Operation::Elsewhere => {}
            Operation::Unread => {
                let start = arguments.lines().next().unwrap_or_default();
                return Some(format!(
                    "{file}: which operation `call({start}` is cannot be read, so nor can whether it takes something \
                     away: write its name whole in the call (decision 0042)"
                ));
            }
        }
    }
    let asks = code.matches("<Confirm").count() + code.matches("data-agent-confirm=").count();
    (taken.len() > asks).then(|| {
        format!(
            "{file} calls {} and asks first in {asks} places: put each under `Confirm` (`@weft/ui`), or say what goes in \
             its control's `data-agent-confirm`, so that neither one stray click nor a browser agent does it (decision \
             0042)",
            taken.join(", ")
        )
    })
}

/// What a call says of its operation.
enum Operation<'a> {
    /// Its name, whole.
    Whole(&'a str),
    /// Nothing: a name or a choice between two stands there.
    Elsewhere,
    /// A part of its name, or something that cannot be read.
    Unread,
}

/// The operation that `arguments`, what stands behind the `(` of a call, start with. A word behind its name (`as Name`)
/// adds nothing to it.
fn operation(arguments: &str) -> Operation<'_> {
    let adds_nothing = |c: char| c == ',' || c == ')' || c.is_alphabetic();
    let Some(quote) = arguments.chars().next() else { return Operation::Unread };
    let Some(rest) = arguments.strip_prefix(['"', '\'', '`']) else { return Operation::Elsewhere };
    match rest.split_once(quote) {
        Some((id, after)) if !id.contains("${") && after.trim_start().starts_with(adds_nothing) => {
            Operation::Whole(id)
        }
        _ => Operation::Unread,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::in_every_layout;

    const ROUTED: &str =
        "  \"marketplace.show\": \"GET /v1/a\",\n  \"marketplace.delete\": \"DELETE /v1/a\",\n";

    #[test]
    fn says_so_when_it_can_read_no_route_that_takes_away() {
        let files = [ROUTES[0].to_owned()];
        assert_eq!(blind(&files, &taking(ROUTED)), None);
        let another_way = ROUTED.replace("\"DELETE /v1/a\"", "[\"DELETE\", \"/v1/a\"]");
        let found = blind(&files, &taking(&another_way)).unwrap();
        assert!(found.contains("no `DELETE` route can be read"), "{found}");
        assert_eq!(blind(&[], &taking("")), None, "a tree without the SDK");
    }

    #[test]
    fn finds_the_marketplace_card_as_it_was() {
        let card = r#"
            onClick={() =>
              void change(
                () => call("marketplace.restore", { service: service.name, backup: backup.id }),
              )
            }
            <Button
              type="button"
              variant="danger"
              onClick={() => void change(() => call("marketplace.delete", { service: service.name }), onChanged, setError)}
            >"#;
        let found = unasked("card.tsx", card, &taking(ROUTED)).unwrap();
        assert!(
            found.contains("calls marketplace.restore, marketplace.delete and asks first in 0"),
            "{found}"
        );
    }

    #[test]
    fn passes_what_asks_first_and_what_only_reads() {
        let card = r#"
            await call("marketplace.show", { service });
            <Button data-agent-confirm={going} onClick={() => call("marketplace.delete", { service })}>
            <Confirm verb="Restore" action={() => call(
              "marketplace.restore", { service, backup })} />"#;
        assert_eq!(unasked("card.tsx", card, &taking(ROUTED)), None);
        let half = card.replace("data-agent-confirm={going} ", "");
        assert!(unasked("card.tsx", &half, &taking(ROUTED)).is_some());
    }

    #[test]
    fn sees_what_is_taken_away_in_every_layout_or_says_it_cannot_read_it() {
        let passed_over =
            [("by a name", "the call does not hold the operation then, only what the name stands for")];
        for whole in [r#"call("app.delete", { name })"#, r#"call<Gone>("app.delete", { name })"#] {
            in_every_layout(whole, "\"app.delete\"", &passed_over, |text| {
                unasked("a.tsx", text, &["app.delete".to_owned()]).is_some_and(|found| {
                    found.contains("calls app.delete and") || found.contains("cannot be read")
                })
            });
        }
        assert!(unasked("a.tsx", "call('app.delete', {})", &["app.delete".to_owned()]).is_some());
    }

    #[test]
    fn refuses_an_operation_put_together_however_often_the_file_asks() {
        for call in [r#"call("app.delet" + more, {})"#, "call(`app.${what}`, {})", "call(`app.delet` + more)"]
        {
            let found = unasked("a.tsx", &format!("<Confirm /><Confirm />{call}"), &taking(ROUTED)).unwrap();
            assert!(found.contains("cannot be read") && found.contains("write its name whole"), "{found}");
        }
    }

    /// As `firewall.tsx` and `share-link.tsx` have it: neither call holds the operation, and neither can be a `DELETE`.
    #[test]
    fn passes_over_an_operation_by_a_name_and_a_choice_between_two() {
        for call in ["call(id, { network })", r#"call(on ? "access.allow" : "access.deny", { app })"#] {
            assert_eq!(unasked("a.tsx", call, &taking(ROUTED)), None, "{call}");
        }
    }

    #[test]
    fn takes_no_text_of_a_page_for_a_call_it_cannot_read() {
        for page in [
            "<p>Each deploy is one API call</p>",
            "<td>per call</td>",
            "<p>Then call <b>now</b>, or call <a href=\"/a\">us</a></p>",
            "<p>One call<br />each</p>",
            r#"<p>One call ("GET" or "POST") each</p>"#,
        ] {
            assert_eq!(unasked("a.tsx", page, &taking(ROUTED)), None, "{page}");
        }
    }

    #[test]
    fn sees_what_is_taken_away_behind_the_text_of_a_page_and_with_its_type_said() {
        for call in [
            r#"<p>a // b</p>; call("marketplace.delete", {});"#,
            r#"call("marketplace.delete" as Operation, {})"#,
            r#"call<{ a: ">" }>("marketplace.delete", {})"#,
        ] {
            let found = unasked("a.tsx", call, &taking(ROUTED)).unwrap_or_default();
            assert!(found.contains("calls marketplace.delete and"), "{call}: {found}");
        }
        let hidden = r#"call</* a > b */ Gone>("marketplace.delete", {})"#;
        assert!(unasked("a.tsx", hidden, &taking(ROUTED)).unwrap().contains("cannot be read"));
    }

    #[test]
    fn counts_nothing_in_a_comment() {
        let call = r#"call("marketplace.delete", { service })"#;
        for comment in [
            "// under `<Confirm`",
            "/* <Confirm */",
            "{/* data-agent-confirm={going} */}",
            "go(); // <Confirm>a</Confirm>",
            "// data-agent-confirm={going} />",
            "//   <Confirm verb=\"x\" /></div>",
        ] {
            assert!(unasked("a.tsx", &format!("{comment}\n{call}"), &taking(ROUTED)).is_some(), "{comment}");
        }
        assert_eq!(unasked("a.tsx", &format!("// {call}\n/* {call} */"), &taking(ROUTED)), None);
    }
}
