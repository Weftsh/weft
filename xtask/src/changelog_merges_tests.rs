// For the times of #769 alone.
use super::problems;

/// `entries` as the changelog has them, with a release below.
fn unreleased(entries: &[&str]) -> String {
    format!(
        "# Changelog\n\n## Unreleased\n\n### Platform\n\n{}\n## 0.1.0 (2026-12-20)\n\n- First.\n",
        entries.concat()
    )
}

/// The one thing wrong with a changelog of `entries`.
fn refused(entries: &[&str]) -> String {
    let found = problems(&unreleased(entries));
    assert_eq!(found.len(), 1, "{found:?}");
    found.concat()
}

fn passes(entries: &[&str]) {
    let found = problems(&unreleased(entries));
    assert!(found.is_empty(), "{found:?}");
}

/// #184, as it would have merged: main's entry, and the same one reworded.
const LIMITS: [&str; 2] = [
    r#"- A project has at most 100 bypass tokens, 750 share links that have not run out and 200 names in its access policy.
  One more is refused, saying what to do; a project that has more keeps them. An agent token for previews can now
  revoke a bypass token that opens previews alone, so a script can clear up the ones it made.
"#,
    r#"- A project has at most 100 bypass tokens, 750 share links and 200 names in its access policy. One more is refused as a
  conflict (409, exit code 6), saying what to do; a project that has more keeps them. A share link counts until a day
  after it runs out, revoked or not: revoking one makes no room, and the refusal says from when the next can be made.
  Nothing caps how many branches a project has previews of yet. An agent token for previews can now revoke a bypass
  token that opens previews alone, so a script can clear up the ones it made.
"#,
];

/// #117: the entry a rewrite left, and the one that has the end of its old wording under it.
const CERTIFICATES: &str = r#"- Custom domains no longer burn Let's Encrypt's failed-validation quota while DNS still points at another host
  (for example Coolify during a zero-downtime cutover). `weft-router` looks the name up before each HTTP-01 order,
  again every 20 seconds, and asks at once when it leads to this server, to the team's edge or to a server that passes
  the challenge on here; a name that plainly leads elsewhere is asked for once an hour until then. Where DNS cannot
  tell (a server behind NAT, a name at Cloudflare) it asks at once, then at most four times an hour, and a certificate
  in force is renewed whatever DNS says, so a server behind NAT, a load balancer or a proxy keeps its certificates.
  `weft servers diagnose` (and `--json`) and project domain status show each host's TLS/ACME standing (waiting on
  DNS, refused with the last ACME error, expired, or active with why its renewal waits), so a `rateLimited` or "pointing
  elsewhere" failure is visible without reading the router's stderr (decision 0210).
"#;
const NAT: &str = r#"- A server behind NAT keeps the public address you gave it: installing Weft on it again keeps `WEFT_PUBLIC_ADDRESS` in
  `/etc/weft/agent.env`, and `self-host.sh` hands its server's agent the `WEFT_ADDRESS` you set (decision 0050).
"#;
const OLD_END: &str = r#"  (for example Coolify during a zero-downtime cutover). `weft-router` waits until the name resolves to this
  server or edge address before any HTTP-01 order, retries that check every 20 seconds with the observed vs
  expected addresses recorded, and as soon as DNS flips fires the first ACME order cleanly.
  `weft servers diagnose` (and `--json`) and project domain status show each host's TLS/ACME standing —
  waiting on DNS, refused with the last ACME error, or active — so a `rateLimited` or "pointing elsewhere"
  failure is visible without reading the router's stderr (decision 0210).
"#;

/// #223: an entry with the last line of the one above it.
const NEON: &str = r#"- weft.sh/marketplace has a page of its own for Self-Hosted Neon: what is decided so far, that it cannot be installed yet, and
  how to give a project the Postgres you have. Another app gets a page once it can be installed.
"#;
const CATALOG_END: &str = "  catalog (held JSON, drift-checked in CI).\n";

#[test]
fn an_entry_reworded_on_one_side_of_a_merge_and_kept_from_both_is_refused() {
    let [first, second] = LIMITS;
    let why = refused(&[first, second]);
    assert!(
        why.starts_with("CHANGELOG.md:10: this entry says what the one on line 7 says (\"an agent token"),
        "{why}"
    );
    passes(&[first]);
    passes(&[second]);
}

#[test]
fn an_entry_kept_from_both_sides_word_for_word_is_refused_wherever_its_lines_break() {
    // #194: joining branches left six entries there twice.
    let once = r#"- A team can pay again when Stripe no longer has the customer or the plan kept of it (deleted in Stripe's dashboard, or
  an operator who moved from test keys to live ones). Before, every try was refused.
"#;
    assert!(refused(&[once, NAT, once]).contains("says what the one on line 7 says"));
    let otherwise = once.replace("\n  ", " ").replace(" Stripe", "\n  Stripe");
    assert!(refused(&[once, &otherwise]).contains("says what the one on line 7 says"));
}

#[test]
fn the_end_of_an_old_wording_under_another_entry_is_refused() {
    assert!(refused(&[CERTIFICATES, NAT, OLD_END]).contains("says what the one on line 7 says"));
    passes(&[CERTIFICATES, NAT]);
    let why = refused(&[NEON, CATALOG_END]);
    assert!(
        why.starts_with("CHANGELOG.md:9: \"catalog (held JSON, drift-checked in CI).\" goes on with"),
        "{why}"
    );
    passes(&[NEON]);
}

#[test]
fn entries_of_their_own_that_share_a_phrase_pass() {
    // The longest two on main shared on 2026-12-22: "though the control plane or its database failed at that moment".
    passes(&[
        r#"- A server that goes offline and a production that goes down are told to the team, in its activity log and by mail,
  though the control plane or its database failed at that moment (decisions 0055 and 0074).
"#,
        r#"- A build that ran out of tries is always shown as failed, and a finished production build always goes live, though the
  control plane or its database failed at that moment; builds left "Building" for ever by it before are ended too
  (decision 0040).
"#,
    ]);
}

#[test]
fn a_sentence_may_start_with_a_name_code_or_a_bracket() {
    passes(&[
        "- A site has a page.\n  weft.sh shows it.\n  `weft open` does too.\n  (decision 0001)\n  macOS as well.\n",
    ]);
    passes(&["- A list of what is new.\n  - one\n  - another\n"]);
}

#[test]
fn a_line_that_ends_with_a_shortened_word_ends_no_sentence() {
    for word in ["e.g.", "(i.e.", "next, vite etc.", "(next, vite etc.)", "next vs."] {
        passes(&[&format!("- Set the framework in your settings, {word}\n  next or vite.\n")]);
    }
}

#[test]
fn a_line_in_no_entry_is_refused() {
    let why = refused(&[CATALOG_END, NEON]);
    assert!(
        why.starts_with("CHANGELOG.md:7: \"catalog (held JSON, drift-checked in CI).\" is in no entry"),
        "{why}"
    );
    passes(&["What this release is about.\n\n", NEON]);
}

#[test]
fn what_was_released_is_left_as_it_is() {
    let [first, second] = LIMITS;
    let text = format!("## Unreleased\n\n## 0.1.0 (2026-12-20)\n\n{first}{second}{NEON}{CATALOG_END}");
    assert!(problems(&text).is_empty());
}
