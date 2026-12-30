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
/// vendors.yml's `stripe` as it was until #631.
const STRIPE: &str = "      - name: Stripe's CLI
        env:
          GH_TOKEN: ${{ github.token }}
        run: |
          mkdir -p \"$RUNNER_TEMP/stripe-cli\" && cd \"$RUNNER_TEMP/stripe-cli\"
          gh release download --repo stripe/stripe-cli --pattern '*_linux_x86_64.tar.gz' --pattern '*checksums*'
          archive=$(ls *_linux_x86_64.tar.gz)
          grep -h \" \\*\\?$archive\\$\" *checksums* | sha256sum -c -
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
    for steps in [REFUSED, CADDY, STRIPE] {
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
    let cache = "      - uses: actions/cache@0057852bfaa89a56745cba8c7296529d2fc39830 # v4.3.0
        id: kept
        with:
          path: archive.tar.gz
          key: archive-2.6.2
";
    for step in [CADDY, STRIPE] {
        let missed = "      - if: steps.kept.outputs.cache-hit != 'true'\n        name:";
        let step = step.replacen("      - name:", missed, 1);
        assert_eq!(said("vendors.yml", &format!("{cache}{step}")), "");
    }
}

/// Without the other job nothing would ever be there to restore, and each run would download it.
#[test]
fn takes_a_cache_that_is_only_restored_when_another_job_keeps_the_same_one() {
    let restored = CACHED.replace("actions/cache@", "actions/cache/restore@");
    assert!(said("ci.yml", &restored).contains("no cached copy"));
    let beside = |other: &str| {
        said("ci.yml", &format!("{restored}  other:\n    runs-on: ubuntu-latest\n    steps:\n{other}"))
    };
    assert_eq!(beside(CACHED), "");
    let cache = CACHED.split_once("      # Why.").unwrap().0;
    for (was, is) in [
        ("actions/cache@", "actions/cache/restore@"),
        ("deny@0.22.3", "deny@0.22.2"),
        ("~/.cargo/bin/cargo-deny", "~/.cargo/bin"),
    ] {
        let found = beside(&cache.replace(was, is));
        assert!(found.contains("no cached copy"), "{was} to {is}: {found}");
    }
}

#[test]
fn knows_another_projects_release_from_wefts_own() {
    let asks = |command: &str| said("heavy.yml", &format!("      - run: |\n          {command}\n"));
    for own in [
        "gh release download \"v$VERSION\" --repo \"$GITHUB_REPOSITORY\" --dir out",
        "gh release download v1 -R ${{ github.repository }}",
        "gh release download v1 --repo=Weftsh/weft",
        "gh release download v1",
        "gh release view v1 --repo stripe/stripe-cli",
    ] {
        assert_eq!(asks(own), "", "{own}");
    }
    for other in [
        "gh release download v1 --repo=stripe/stripe-cli",
        "gh release download v1 -R \"stripe/stripe-cli\"",
        "gh release download v1 --repo Weftsh/weft-tools",
        "gh release download v1 \\\n            --repo stripe/stripe-cli",
        "gh release download v1 && gh release download v2 --repo stripe/stripe-cli",
    ] {
        assert!(asks(other).contains("no cached copy"), "{other}");
    }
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
fn leaves_what_is_shipped_without_a_cache_and_holds_every_other_workflow() {
    assert_eq!(said("release.yml", REFUSED), "");
    for name in ["heavy.yml", "vendors.yml", "pebble.yml"] {
        assert_ne!(said(name, REFUSED), "", "{name}");
    }
}
