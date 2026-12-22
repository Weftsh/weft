//! That every `buildah build` is given a raised `nofile` ulimit (decision 0204): the argv carries it, and a
//! real Dockerfile `RUN` sees `ulimit -n` at that ceiling and can open more than 2,048 files at once.

use super::nofile;
use super::testing::Own;

#[test]
fn every_build_passes_ulimit_nofile_clamped_to_the_host() {
    let n = nofile::for_host().expect(
        "host hard nofile must be known so buildah gets --ulimit (raise the agent limit, or set a finite hard RLIMIT_NOFILE)",
    );
    let own = Own::wrapped("nofile", "printf '%s\\n' \"$*\" >>\"${0%/*}/argv.log\"");
    let checkout = own.checkout("shop", &[("Dockerfile", "FROM scratch\nCOPY hi /hi\n"), ("hi", "hi\n")]);
    own.build(&checkout).config.unwrap();
    let said = std::fs::read_to_string(own.dir.path().join("argv.log")).unwrap();
    let expected = format!("--ulimit {}", nofile::arg(n));
    assert!(said.lines().any(|line| line.contains(&expected)), "buildah was not given {expected}: {said}");
    assert_eq!(nofile::argv(), Some(["--ulimit".to_owned(), nofile::arg(n)]));
}

#[test]
fn a_dockerfile_run_sees_the_raised_limit_and_opens_thousands_of_files() {
    let n = nofile::for_host().expect(
        "host hard nofile must be known so Dockerfile RUN sees a raised ulimit -n (finite hard RLIMIT_NOFILE required)",
    );
    let own = Own::new("nofile-run").with_base();
    // Prove the soft limit, then open well past the default 1,024 that caused EMFILE.
    let run = "got=$(ulimit -n) && echo \"$got\" > /nofile.txt \
        && i=0 && while [ \"$i\" -lt 3000 ]; do eval \"exec $((i+20))<>/dev/null\" || exit 1; i=$((i+1)); done \
        && echo opened_3000 > /opened.txt";
    let built =
        own.build(&own.checkout("shop", &[("Dockerfile", &format!("FROM localhost/base\nRUN {run}\n"))]));
    assert_eq!(built.file("nofile.txt").trim().parse::<u64>().unwrap(), n, "ulimit -n inside RUN");
    assert_eq!(built.file("opened.txt").trim(), "opened_3000");
}

#[test]
fn ulimit_argv_matches_nofile_for_host() {
    match nofile::for_host() {
        Some(n) => assert_eq!(nofile::argv(), Some(["--ulimit".to_owned(), nofile::arg(n)])),
        None => assert_eq!(nofile::argv(), None),
    }
}

#[test]
fn raise_matches_what_an_upgraded_agent_with_soft_1024_needs() {
    // Pure: systemd's common pre-LimitNOFILE shape (soft 1024, hard hundreds of thousands).
    let next = nofile::desired(Some(1_024), Some(524_288), false).expect("soft rises on upgrade");
    assert_eq!(next.current, Some(nofile::OPEN_FILES));
    assert_eq!(next.maximum, Some(524_288));
    // Live: calling raise at every start is safe (idempotent).
    let n = nofile::raise().expect("raise");
    assert_eq!(nofile::raise().expect("again"), n);
    assert!(n >= 1_024, "{n}");
}
