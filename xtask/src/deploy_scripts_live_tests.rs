//! `verify-live.sh`, whose word puts a deploy back: what it makes of a wrong answer, and of none.

use crate::test_programs::program;
use std::process::Output;

use super::sandbox::{repo_root, temp_dir, write_executable};
use super::{VERIFY_LIVE, asked_by_hand};

/// Runs one check of the script with a `curl` that does what `curl` says, its calls counted in `$CALLS`.
fn checks(label: &str, call: &str, curl: &str) -> (Output, usize) {
    let dir = temp_dir(label);
    std::fs::create_dir_all(&dir).expect("mkdir");
    write_executable(&dir.join("curl"), &format!("#!/bin/bash\necho call >> \"$CALLS\"\n{curl}\n"));
    let script = format!(
        "set -euo pipefail; tmp_dir=$DIR; RETRIES=4; SLEEP_SECS=0\n\
         eval \"$(sed -n '/^[a-z0-9_]*() {{/,/^}}/p' \"$SCRIPT\")\"\n{call}"
    );
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap_or_default());
    let out = program("bash")
        .args(["-c", &script])
        .env("PATH", path)
        .env("DIR", &dir)
        .env("CALLS", dir.join("calls"))
        .env("SCRIPT", repo_root().join(VERIFY_LIVE))
        .output()
        .expect("run bash");
    let calls = std::fs::read_to_string(dir.join("calls")).unwrap_or_default().lines().count();
    let _ = std::fs::remove_dir_all(&dir);
    (out, calls)
}

#[test]
fn a_request_lost_on_its_way_is_asked_again_and_a_wrong_answer_is_not() {
    let call = "check_post_rejected https://app.weft.test/v1/feedback";
    let late = "[ \"$(wc -l < \"$CALLS\")\" -ge 3 ] || { printf 000; exit 28; }; printf 401";
    let (out, calls) = checks("live-late", call, late);
    assert!(out.status.success() && calls == 3, "{calls}: {out:?}");
    let (out, calls) = checks("live-wrong", call, "printf 200");
    assert!(!out.status.success() && calls == 1, "{calls}: {out:?}");
    let (out, calls) = checks("live-none", call, "printf 000; exit 28");
    assert!(!out.status.success() && calls == 4, "{calls}: {out:?}");
}

/// Both halves of what a client reads before it signs in: the resource's own word, and where a refusal points.
#[test]
fn an_mcp_client_signs_in_only_where_the_name_says_it_is_itself() {
    let answers = |resource: &str, points: &str| {
        format!(
            r#"while [ $# -gt 0 ]; do case "$1" in -o) out=$2; shift ;; -D) head=$2; shift ;; esac; shift; done
if [ -n "${{head:-}}" ]; then
  printf 'www-authenticate: Bearer resource_metadata="{points}/.well-known/oauth-protected-resource/v1/mcp"\r\n' > "$head"
  printf 401
else
  printf '{{"resource":"{resource}/v1/mcp"}}' > "$out"
  printf 200
fi"#
        )
    };
    let (mcp, app) = ("https://mcp.weft.test", "https://app.weft.test");
    for (resource, points, signs_in) in [(mcp, mcp, true), (app, mcp, false), (mcp, app, false)] {
        let (out, _) = checks("live-mcp", &format!("check_mcp_sign_in {mcp}"), &answers(resource, points));
        assert_eq!(out.status.success(), signs_in, "{resource} {points}: {out:?}");
    }
}

#[test]
fn a_check_that_asks_by_hand_is_refused() {
    let script = "status_of() {\n  curl -sS \"$@\"\n}\n# curl by hand\ncheck_x() {\n  code=$(curl -s \"$1\" || true)\n}\n";
    assert_eq!(asked_by_hand(script).len(), 1);
    assert!(asked_by_hand(script)[0].starts_with(".github/deploy/verify-live.sh:6:"));
}
