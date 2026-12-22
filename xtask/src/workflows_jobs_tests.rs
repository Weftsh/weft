//! How one job of a workflow is read.

use super::*;

#[test]
fn parse_needs_inline_list() {
    let lines: &[&str] = &[];
    let mut at = 0;
    assert_eq!(parse_needs("[plan, rust, site]", &mut at, lines, 4), vec!["plan", "rust", "site"]);
}

#[test]
fn jobs_reads_gates_and_oidc() {
    let text = r#"
jobs:
  plan:
    runs-on: ubuntu-latest
    steps:
      - run: true
  gates:
    if: always() && !cancelled()
    needs: [plan]
    steps:
      - env:
          PLAN: ${{ needs.plan.result }}
        run: "[ \"$PLAN\" = success ]"
  npm:
    permissions:
      id-token: write
    steps:
      - uses: actions/setup-node@v4
        with:
          node-version: "20"
      - run: npm publish --access public
"#;
    let parsed = jobs(text);
    assert_eq!(parsed.iter().map(|j| j.name.as_str()).collect::<Vec<_>>(), ["plan", "gates", "npm"]);
    let gates = parsed.iter().find(|j| j.name == "gates").unwrap();
    assert_eq!(gates.needs, ["plan"]);
    assert!(gates.if_condition.as_deref().unwrap().contains("always()"));
    assert!(gates.body.contains("needs.plan.result"));
    let npm = parsed.iter().find(|j| j.name == "npm").unwrap();
    assert!(npm.id_token_write);
    assert!(npm.steps.iter().any(|s| s.run.as_deref().is_some_and(|r| r.contains("npm publish"))));
}
