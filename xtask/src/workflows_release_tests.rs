use super::release_problems;

/// The shape release.yml must keep: Linux publish never waits on macos-latest (decision 0216).
const GOOD: &str = r#"
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - run: true
  build-linux:
    needs: check
    runs-on: ubuntu-latest
    steps:
      - run: true
  build-macos:
    needs: check
    runs-on: macos-latest
    env:
      TARGET: aarch64-apple-darwin
    steps:
      - run: true
  dashboard:
    needs: check
    runs-on: ubuntu-latest
    steps:
      - run: true
  pack:
    needs: [build-linux, dashboard]
    runs-on: ubuntu-latest
    steps:
      - run: true
  sign:
    needs: pack
    runs-on: ubuntu-latest
    steps:
      - run: true
  publish:
    needs: sign
    runs-on: ubuntu-latest
    steps:
      - run: true
  publish-macos:
    needs: [publish, build-macos]
    runs-on: ubuntu-latest
    steps:
      - run: bash tools/release/extend-sums.sh dist key.pem 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
  npm:
    needs: publish
    runs-on: ubuntu-latest
    steps:
      - run: true
"#;

#[test]
fn accepts_linux_publish_decoupled_from_macos() {
    assert_eq!(release_problems("release.yml", GOOD), Vec::new());
}

#[test]
fn ignores_other_workflows() {
    let broken = GOOD.replace("needs: sign", "needs: [sign, build-macos]");
    assert_eq!(release_problems("ci.yml", &broken), Vec::new());
}

#[test]
fn rejects_publish_that_needs_build_macos() {
    let text = GOOD.replace("needs: sign", "needs: [sign, build-macos]");
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("`publish` must not need `build-macos`")), "{found:?}");
}

#[test]
fn rejects_pack_that_needs_build_macos() {
    let text =
        GOOD.replace("needs: [build-linux, dashboard]", "needs: [build-linux, build-macos, dashboard]");
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("`pack` must not need `build-macos`")), "{found:?}");
}

#[test]
fn rejects_the_pre_0216_matrix_that_blocked_v0_1_10() {
    // Run 50930661479: one `build` job with macos-latest in the matrix; publish needed that job.
    let text = r#"
jobs:
  build:
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        include:
          - os: ubuntu-latest
          - os: macos-latest
    steps:
      - run: true
  dashboard:
    runs-on: ubuntu-latest
    steps:
      - run: true
  publish:
    needs: [build, dashboard]
    runs-on: ubuntu-latest
    steps:
      - run: true
  npm:
    needs: publish
    runs-on: ubuntu-latest
    steps:
      - run: true
"#;
    let found = release_problems("release.yml", text);
    assert!(found.iter().any(|(_, p)| p.contains("build-macos")), "{found:?}");
    assert!(found.iter().any(|(_, p)| p.contains("publish-macos")), "{found:?}");
}

#[test]
fn rejects_npm_waiting_on_macos() {
    let text = GOOD.replace("  npm:\n    needs: publish\n", "  npm:\n    needs: [publish, publish-macos]\n");
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("`npm` must not wait on macOS")), "{found:?}");
}

#[test]
fn rejects_intel_mac_cli_builds() {
    let text = GOOD.replace(
        "TARGET: aarch64-apple-darwin",
        "TARGET: x86_64-apple-darwin\n      # also aarch64-apple-darwin so the positive check still passes",
    );
    let found = release_problems("release.yml", &text);
    assert!(found.iter().any(|(_, p)| p.contains("must not build x86_64-apple-darwin")), "{found:?}");
    // A negative guard line that only mentions the name is fine.
    let guard = format!("{GOOD}\n      - run: '! grep -F x86_64-apple-darwin dist/SHA256SUMS'\n");
    assert_eq!(release_problems("release.yml", &guard), Vec::new());
}

#[test]
fn rejects_sh_invocation_of_extend_sums() {
    for (bad, why) in [
        ("sh tools/release/extend-sums.sh", "bare sh"),
        ("/bin/sh tools/release/extend-sums.sh", "/bin/sh"),
        ("sh -e tools/release/extend-sums.sh", "sh -e"),
        ("sh ./tools/release/extend-sums.sh", "sh ./tools"),
    ] {
        let text = GOOD.replace("bash tools/release/extend-sums.sh", bad);
        let found = release_problems("release.yml", &text);
        assert!(
            found.iter().any(|(_, p)| p.contains("bash") && p.contains("extend-sums")),
            "{why}: {found:?}"
        );
    }
    // A comment that names `sh` must not trip the gate.
    let commented = format!("{GOOD}\n      # was: sh tools/release/extend-sums.sh\n");
    assert_eq!(release_problems("release.yml", &commented), Vec::new());
}
