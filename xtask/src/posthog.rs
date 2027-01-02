//! Static gates that keep weft.sh's PostHog pageviews from silently breaking again: the public key's shape,
//! the marketing site's analytics bootstrap, deploy-build.yml's build-time checks, the live verifier, and the
//! dashboard CSP's same-origin `connect-src` (so `/v1/client-errors` and `/v1/feedback` stay permitted).

use std::path::Path;

/// A well-formed PostHog project API key: `phc_` then at least 40 alphanumeric characters, nothing else.
pub(crate) fn key_ok(key: &str) -> bool {
    let Some(rest) = key.strip_prefix("phc_") else {
        return false;
    };
    rest.len() >= 40 && rest.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Why `key` is refused, or `None` when it is well-formed.
pub(crate) fn key_problem(key: &str) -> Option<&'static str> {
    if key.is_empty() {
        return Some("empty");
    }
    if key.chars().any(|c| c.is_whitespace()) {
        return Some("contains whitespace");
    }
    if key.contains("cannot access") {
        return Some("contains shell error text");
    }
    if !key_ok(key) {
        return Some("does not match ^phc_[A-Za-z0-9]{40,}$");
    }
    None
}

const ANALYTICS: &str = "web/site/src/scripts/analytics.ts";
/// Where the site that is deployed is built.
const DEPLOY_BUILD_YML: &str = ".github/workflows/deploy-build.yml";
const VERIFY_LIVE: &str = ".github/deploy/verify-live.sh";
const POSTHOG_KEY_SH: &str = ".github/deploy/posthog-key.sh";
const PAGE_POLICY: &str = "bins/control-plane/src/http/page_policy.rs";

/// What must stay true of the marketing site's PostHog bootstrap.
const ANALYTICS_NEEDLES: &[&str] = &[
    "posthog.init",
    "capture_pageview: true",
    "register({\n    product: \"weft\",\n    source: \"weft-frontend\",\n    surface: surfaceOf(location.hostname),\n    app: \"weft\",\n    environment: environmentOf(location.hostname),\n    release: RELEASE,\n  })",
    r#"/^phc_[A-Za-z0-9]{40,}$/"#,
];

/// What deploy-build.yml must do with the PostHog secret and the built site bundle.
const DEPLOY_NEEDLES: &[&str] = &[
    "PUBLIC_POSTHOG_KEY: ${{ secrets.WEFT_POSTHOG_KEY }}",
    "posthog-key.sh validate",
    "posthog-key.sh check-bundle",
    "site/dist/_astro",
];

/// What the live verifier must check after a deploy.
const VERIFY_NEEDLES: &[&str] = &[
    "posthog-key.sh",
    "valid_posthog_key",
    "product:",
    "surface:",
    "us.i.posthog.com",
    "us-assets.i.posthog.com",
    "/flags/?v=2",
];

/// The well-formed key shape the gates and deploy scripts agree on.
const VALID_EXAMPLE: &str = "phc_nThDars5abQiqgHtymF4RGqU7HZKsGCUmmrtwGvFC9Uw";

/// The malformed `WEFT_POSTHOG_KEY` that once baked into weft.sh (`401 API key is not valid: too_long`).
const MALFORMED_FIXTURE: &str = "ls: cannot access '/tmp/.phk': No such file or directory\nphc_nThDars5abQiqgHtymF4RGqU7HZKsGCUmmrtwGvFC9Uw";

/// Static problems that would let a malformed PostHog key, a broken analytics bootstrap, or a CSP that
/// blocks the dashboard's own posts reach production unnoticed.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    found.extend(validator_regression());
    found.extend(file_has(root, ANALYTICS, ANALYTICS_NEEDLES));
    found.extend(file_has(root, DEPLOY_BUILD_YML, DEPLOY_NEEDLES));
    found.extend(file_has(root, VERIFY_LIVE, VERIFY_NEEDLES));
    found.extend(file_has(root, POSTHOG_KEY_SH, &["valid_posthog_key", r"^phc_[A-Za-z0-9]{40,}$"]));
    found.extend(csp_keeps_self(root));
    found
}

fn validator_regression() -> Vec<String> {
    let mut found = Vec::new();
    if !key_ok(VALID_EXAMPLE) || key_problem(VALID_EXAMPLE).is_some() {
        found.push("PostHog key validator refuses a well-formed phc_… key".into());
    }
    if key_ok("") || key_problem("").is_none() {
        found.push("PostHog key validator must refuse an empty key".into());
    }
    if key_ok(MALFORMED_FIXTURE) || key_problem(MALFORMED_FIXTURE).is_none() {
        found.push(
            "PostHog key validator must refuse the malformed WEFT_POSTHOG_KEY fixture that broke weft.sh pageviews"
                .into(),
        );
    }
    found
}

fn file_has(root: &Path, rel: &str, needles: &[&str]) -> Vec<String> {
    let text = match std::fs::read_to_string(root.join(rel)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{rel} cannot be read: {error}")],
    };
    needles
        .iter()
        .filter(|needle| !text.contains(*needle))
        .map(|needle| format!("{rel}: missing `{needle}` (PostHog telemetry gate)"))
        .collect()
}

fn csp_keeps_self(root: &Path) -> Vec<String> {
    let text = match std::fs::read_to_string(root.join(PAGE_POLICY)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{PAGE_POLICY} cannot be read: {error}")],
    };
    // The dashboard posts browser errors and feedback to the control plane itself; connect-src must keep 'self'.
    if text.contains("connect-src 'self'") {
        Vec::new()
    } else {
        vec![format!(
            "{PAGE_POLICY}: missing `connect-src 'self'` (dashboard /v1/client-errors and /v1/feedback need it)"
        )]
    }
}

#[cfg(test)]
#[path = "posthog_tests.rs"]
mod tests;
