use super::*;

fn all() -> Vec<String> {
    ["proxy_header", "query", "url_path"].map(str::to_owned).to_vec()
}

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn runs_every_target_for_five_minutes_when_nothing_is_named() {
    assert_eq!(choose(&[], &all()).unwrap(), (300, all()));
}

#[test]
fn runs_only_the_targets_named_for_the_time_given() {
    let (seconds, chosen) = choose(&args(&["--time", "60", "query", "url_path"]), &all()).unwrap();
    assert_eq!((seconds, chosen), (60, args(&["query", "url_path"])));
}

#[test]
fn refuses_a_target_that_does_not_exist_and_a_time_that_is_not_a_number() {
    let unknown = choose(&args(&["proxy"]), &all()).unwrap_err().to_string();
    assert!(
        unknown.contains("no fuzz target proxy") && unknown.contains("proxy_header, query, url_path"),
        "{unknown}"
    );
    assert!(choose(&args(&["--time", "soon"]), &all()).is_err());
    assert!(choose(&args(&["--time"]), &all()).is_err());
}

/// `targets` lists `fuzz/fuzz_targets/` below the root it is given, and a change there runs this test (`READ_BY_TESTS`).
#[test]
fn finds_a_target_for_every_fuzzer_in_the_shell() {
    let found = targets(crate::own_tree::whole()).unwrap();
    assert!(
        found.contains(&"url_path".to_owned()) && found.contains(&"upload_archive".to_owned()),
        "{found:?}"
    );
}

#[test]
fn reads_the_host_the_nightly_builds_for() {
    let verbose = "rustc 1.101.0-nightly (0123456789 2026-11-14)\nbinary: rustc\ncommit-hash: 0123456789\n\
                   host: x86_64-unknown-linux-gnu\nrelease: 1.101.0-nightly\nLLVM version: 21.1.3\n";
    assert_eq!(host_of(verbose), Some("x86_64-unknown-linux-gnu"));
    assert_eq!(host_of("rustc 1.101.0-nightly\n"), None);
}

// cargo-fuzz otherwise builds for the target its own program was built for, which on GitHub's runner (a cargo-fuzz
// built for musl) is one the sanitizer refuses and the nightly has no `core` for.
#[test]
fn builds_and_runs_each_target_for_the_nightlys_own_host() {
    let host = "x86_64-unknown-linux-gnu";
    let build = build_args("query", host);
    assert_eq!(build, args(&["+nightly-2026-11-15", "fuzz", "build", "-O", "--target", host, "query"]));
    let run = run_args("query", host, 60);
    let dashes = run.iter().position(|word| word == "--").unwrap();
    let target = run.iter().position(|word| word == "--target").unwrap();
    assert!(target < dashes && run[target + 1] == host, "{run:?}");
    assert!(run.contains(&"-max_total_time=60".to_owned()), "{run:?}");
}
