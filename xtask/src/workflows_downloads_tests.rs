//! The rule against the steps as they stood when a refused download stopped a deploy (#628).

use super::super::jobs;

/// ci.yml's `lint` as it was in run 51467335623.
const REFUSED: &str =
    "      - uses: taiki-e/install-action@cb21635faa06ceaf680d847699fdb2eecaf38b39 # v2.91.6
        with:
          tool: cargo-deny,cargo-machete@0.10.1
";
const CACHED: &str = "      - id: tools
        uses: actions/cache@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0
        with:
          path: |
            ~/.cargo/bin/cargo-deny
            ~/.cargo/bin/cargo-machete
          key: tools-cargo-deny@0.22.3-cargo-machete@0.10.1
      # Why.
      - if: steps.tools.outputs.cache-hit != 'true'
        uses: taiki-e/install-action@cb21635faa06ceaf680d847699fdb2eecaf38b39 # v2.91.6
        with:
          tool: cargo-deny@0.22.3,cargo-machete@0.10.1
";
/// The same job's neighbour, which fetched its archive by hand.
const CADDY: &str = "      - name: Caddy
        run: |
          curl -fsSL --retry 3 -o \"$RUNNER_TEMP/caddy.tar.gz\" \\
            \"https://github.com/caddyserver/caddy/releases/download/v$CADDY/caddy_${CADDY}_linux_amd64.tar.gz\"
";

fn said(name: &str, steps: &str) -> String {
    let text = format!("jobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n{steps}");
    super::problems(name, &text, &jobs(&text))
        .into_iter()
        .map(|(line, why)| format!("{line}: {why}\n"))
        .collect()
}

#[test]
fn refuses_a_tool_or_an_archive_with_no_cached_copy() {
    for steps in [REFUSED, CADDY] {
        let found = said("ci.yml", steps);
        assert!(found.starts_with("5: downloads a release with no cached copy"), "{found}");
    }
    let toolchain = "      - uses: actions/cache@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0
        with:
          path: ~/.rustup
          key: rustup
      - run: cargo --version
";
    assert!(said("ci.yml", &format!("{toolchain}{REFUSED}")).contains("no cached copy"));
}

#[test]
fn takes_a_download_that_runs_only_when_the_cache_before_it_had_nothing() {
    assert_eq!(said("ci.yml", CACHED), "");
    let caddy = CADDY.replace(
        "      - name: Caddy",
        "      - if: steps.caddy.outputs.cache-hit != 'true'\n        name: Caddy",
    );
    let cache = "      - uses: actions/cache@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0
        id: caddy
        with:
          path: caddy.tar.gz
          key: caddy-2.6.2
";
    assert_eq!(said("ci.yml", &format!("{cache}{caddy}")), "");
}

#[test]
fn refuses_a_cache_that_is_not_asked_first() {
    for (was, is) in [
        ("      - if: steps.tools.outputs.cache-hit != 'true'\n        uses: taiki", "      - uses: taiki"),
        ("steps.tools.outputs", "steps.other.outputs"),
        ("      - id: tools\n        uses", "      - uses"),
        ("cache-hit != 'true'", "cache-hit == 'true'"),
    ] {
        let found = said("ci.yml", &CACHED.replace(was, is));
        assert!(found.contains("also when the cache before it has it"), "{is}: {found}");
    }
}

#[test]
fn refuses_a_cache_that_may_hold_another_version_or_not_every_tool() {
    let newest = CACHED.replace("tool: cargo-deny@0.22.3", "tool: cargo-deny");
    assert!(said("ci.yml", &newest).contains("say `cargo-deny@<version>`"));
    let bumped = CACHED.replace("tool: cargo-deny@0.22.3", "tool: cargo-deny@0.22.4");
    assert!(said("ci.yml", &bumped).contains("its key is `tools-cargo-deny@0.22.4-cargo-machete@0.10.1`"));
    let one = CACHED.replace("            ~/.cargo/bin/cargo-machete\n", "");
    assert!(said("ci.yml", &one).contains("add `~/.cargo/bin/cargo-machete` to its path"));
}

#[test]
fn leaves_what_is_shipped_without_a_cache_and_what_is_started_by_hand_as_it_is() {
    for name in ["release.yml", "vendors.yml", "pebble.yml"] {
        assert_eq!(said(name, REFUSED), "", "{name}");
    }
    assert_ne!(said("heavy.yml", REFUSED), "");
}
