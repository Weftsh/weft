//! What the dashboard takes away is asked about first: a `DELETE` of the API's is called from under `Confirm`, or from a
//! control that carries `data-agent-confirm`, which is all that keeps a browser agent off it (decision 0042). The
//! marketplace's card had a Delete, a Restore and a Link that each acted on one click, a browser agent's too.

use std::path::Path;

/// Where the contract's routes are, generated: `"networks.delete": ["DELETE", "/v1/networks/{network}"],`.
const ROUTES: [&str; 2] = ["web/sdk/src/operations.ts", "web/sdk/src/marketplace-operations.ts"];

/// Operations that take away what was there with another method.
const ALSO: [&str; 1] = ["marketplace.restore"];

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    let taking = taking(&ROUTES.map(read).concat());
    let pages = files.iter().filter(|file| file.starts_with("web/dashboard/src/") && file.ends_with(".tsx"));
    pages.filter_map(|file| unasked(file, &read(file), &taking)).collect()
}

/// The operations whose route is a `DELETE`, and `ALSO`.
fn taking(routes: &str) -> Vec<String> {
    let deletes = routes.lines().filter(|line| line.contains(": [\"DELETE\","));
    let ids = deletes.filter_map(|line| line.trim().strip_prefix('"')?.split('"').next());
    ids.chain(ALSO).map(str::to_owned).collect()
}

/// What `text` takes away beyond the controls in it that ask first.
fn unasked(file: &str, text: &str, taking: &[String]) -> Option<String> {
    let calls = text
        .split("call(")
        .skip(1)
        .filter_map(|after| after.trim_start().strip_prefix('"')?.split('"').next());
    let calls: Vec<&str> = calls.filter(|id| taking.iter().any(|one| one == id)).collect();
    let asks = text.matches("<Confirm").count() + text.matches("data-agent-confirm=").count();
    (calls.len() > asks).then(|| {
        format!(
            "{file} calls {} and asks first in {asks} places: put each under `Confirm` (`@weft/ui`), or say what goes in \
             its control's `data-agent-confirm`, so that neither one stray click nor a browser agent does it (decision \
             0042)",
            calls.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTED: &str =
        "  \"marketplace.show\": [\"GET\", \"/v1/a\"],\n  \"marketplace.delete\": [\"DELETE\", \"/v1/a\"],\n";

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
}
