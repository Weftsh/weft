//! The events an operator's Stripe endpoint must send, the same in the three places that say so (decision 0198): the
//! control plane's list, the guide an operator sets the endpoint up by, and the suite that runs against Stripe itself.
//! `invoice.paid` was handled and in neither of the other two, so nobody who followed the guide was ever credited for
//! a referral, and nothing said so.

use std::collections::BTreeSet;
use std::path::Path;

use crate::scan::strip_comments_preserving_newlines;

const LIST: &str = "bins/control-plane/src/billing.rs";
const GUIDE: &str = "docs/self-hosting.md";
const SUITE: &str = "tools/stripe-test.sh";

pub(super) fn shape(root: &Path) -> Vec<String> {
    let mut texts = [LIST, GUIDE, SUITE].into_iter().map(|path| {
        std::fs::read_to_string(root.join(path)).map_err(|error| format!("{path} cannot be read: {error}"))
    });
    let (Some(list), Some(guide), Some(suite)) = (texts.next(), texts.next(), texts.next()) else {
        return Vec::new();
    };
    match (list, guide, suite) {
        (Ok(list), Ok(guide), Ok(suite)) => differ(&list, &guide, &suite),
        (list, guide, suite) => [list, guide, suite].into_iter().filter_map(Result::err).collect(),
    }
}

/// What the guide or the suite leaves out of the control plane's list, or names beside it.
fn differ(list: &str, guide: &str, suite: &str) -> Vec<String> {
    let list = strip_comments_preserving_newlines(list);
    let handled = quoted(between(&list, "const STRIPE_EVENTS", "];"), '"');
    if handled.is_empty() {
        return vec![format!("{LIST}: no `STRIPE_EVENTS`, the events the webhook acts on")];
    }
    let guide = quoted(between(guide, "so its endpoint sends", "(the control plane lists them"), '`');
    let suite = suite
        .lines()
        .filter_map(|line| line.strip_prefix("EVENTS=").or_else(|| line.strip_prefix("EVENTS+=")))
        .flat_map(|events| events.split(','))
        .filter(|event| !event.is_empty())
        .collect();
    [(GUIDE, guide), (SUITE, suite)]
        .into_iter()
        .filter(|(_, named)| *named != handled)
        .map(|(path, named)| {
            let missing: Vec<_> = handled.difference(&named).copied().collect();
            let extra: Vec<_> = named.difference(&handled).copied().collect();
            format!(
                "{path}: the events Stripe's endpoint must send are {LIST}'s STRIPE_EVENTS; it leaves out [{}] and \
                 names [{}] beside them",
                missing.join(", "),
                extra.join(", ")
            )
        })
        .collect()
}

/// The text of `text` after `from` and before the next `to`, or nothing.
fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    text.split_once(from).and_then(|(_, rest)| rest.split_once(to)).map_or("", |(found, _)| found)
}

/// What stands between two `quote`s in `text`.
fn quoted(text: &str, quote: char) -> BTreeSet<&str> {
    text.split(quote).skip(1).step_by(2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{Strings, at_the_edges};

    const HANDLED: &str = r#"pub const STRIPE_EVENTS: [&str; 2] = [
    "checkout.session.completed",
    "invoice.paid",
];"#;

    #[test]
    fn this_trees_guide_and_suite_name_every_event_the_webhook_acts_on() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the workspace");
        assert_eq!(shape(root), Vec::<String>::new());
    }

    /// The guide and the suite as they were: `invoice.paid` acted on, and in neither.
    #[test]
    fn refuses_an_event_the_guide_or_the_suite_leaves_out() {
        let guide =
            "it is sent, so its endpoint sends `checkout.session.completed` (the control plane lists them";
        let found = differ(HANDLED, guide, "EVENTS=checkout.session.completed\n");
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().all(|said| said.contains("leaves out [invoice.paid]")), "{found:?}");
        assert!(found[0].starts_with(GUIDE) && found[1].starts_with(SUITE), "{found:?}");
    }

    /// The list as Rust reads it: what a comment holds is no event, and ends neither an event nor the list.
    #[test]
    fn reads_no_more_of_the_list_than_rust_does() {
        let guide = "so its endpoint sends `invoice.paid` and `checkout.session.completed` (the control plane lists them";
        let suite = "EVENTS=invoice.paid,checkout.session.completed\n";
        for comment in [
            "// Stripe's \" is as good as its word.",
            "// Once `];` ended the list here.",
            "/* \"invoice.voided\", when it is acted on */",
        ] {
            let above = HANDLED.replacen("    \"invoice", &format!("    {comment}\n    \"invoice"), 1);
            let beside = HANDLED.replacen("paid\",", &format!("paid\", {comment}"), 1);
            for list in [above, beside] {
                assert_eq!(differ(&list, guide, suite), Vec::<String>::new(), "{list}");
            }
        }
    }

    #[test]
    fn takes_the_same_events_in_any_order_and_refuses_one_the_webhook_does_not_act_on() {
        let guide = "so its endpoint sends `invoice.paid` and `checkout.session.completed` (the control plane lists them";
        let suite = "EVENTS=invoice.paid\nEVENTS+=,checkout.session.completed\n";
        assert_eq!(differ(HANDLED, guide, suite), Vec::<String>::new());
        let more = format!("{suite}EVENTS+=,invoice.voided\n");
        let found = differ(HANDLED, guide, &more);
        assert!(found.len() == 1 && found[0].contains("names [invoice.voided]"), "{found:?}");
        assert!(differ("", guide, suite)[0].contains("no `STRIPE_EVENTS`"));
    }

    #[test]
    fn is_asked_the_hard_cases() {
        let strings = Strings::Read("each event it looks for is one");
        at_the_edges(HANDLED, strings, |text| {
            differ(text, "", "").iter().any(|said| said.contains("invoice.paid"))
        });
    }
}
