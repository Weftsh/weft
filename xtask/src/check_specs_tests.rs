//! `tools/check-specs.sh` with a `java` of the test's own: what it does with a run of TLC that stands still (#1377).
//! TLC 1.7.4 can lose a wake-up, and then waits for itself for ever at no processor time.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Output;

use crate::temp_folder::TempFolder;
use crate::test_programs::program;

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/check-specs.sh");

/// A `java` that answers as TLC does for a model that holds and for a config that must break, once `$FIRST` is done.
/// Of its arguments it reads the one after `-config`.
const JAVA: &str = r#"#!/usr/bin/env bash
[ "$1" = -version ] && exit 0
while [ "$1" != -config ]; do shift; done
config=${2%.cfg}
eval "$FIRST"
case "$config" in
  *.must-fail*) echo "Error: Invariant NeverOver is violated."; exit 12 ;;
  *) echo "Model checking completed. No error has been found."; echo "9 distinct states found" ;;
esac
"#;

/// The hash the script wants of TLC, so that it takes the empty file in the cache for it and fetches nothing.
const SHA256SUM: &str = "#!/bin/sh\nsed -n 's/^SHA256=//p' \"$SCRIPT\"\n";

/// What the script says of `CloudLimitMC` and its must-fail configs, and whether it is content, when each run of TLC does
/// `first` before it answers. `ps` is a program to stand in the system's place.
fn checked(first: &str, ps: Option<&str>) -> (String, bool) {
    checked_part("1/1", first, ps)
}

/// The same of one `part` of those configs.
fn checked_part(part: &str, first: &str, ps: Option<&str>) -> (String, bool) {
    let dir = TempFolder::new("check-specs");
    let bin = dir.join("bin");
    std::fs::create_dir_all(dir.join("weft")).unwrap();
    std::fs::create_dir(&bin).unwrap();
    let script = std::fs::read_to_string(SCRIPT).unwrap();
    let version = script.lines().find_map(|line| line.strip_prefix("VERSION=")).unwrap();
    std::fs::write(dir.join(format!("weft/tla2tools-{version}.jar")), "").unwrap();
    put(&bin, "java", JAVA);
    put(&bin, "sha256sum", SHA256SUM);
    if let Some(ps) = ps {
        put(&bin, "ps", ps);
    }
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let Output { status, stdout, stderr } = program("bash")
        .args([SCRIPT, "--part", part, "CloudLimitMC"])
        .env("PATH", path)
        .env("JAVA", bin.join("java"))
        .env("SCRIPT", SCRIPT)
        .env("FIRST", first)
        .env("STATE", &*dir)
        .env("XDG_CACHE_HOME", &*dir)
        .env("TLC_STILL", "2")
        .output()
        .unwrap();
    (String::from_utf8([stdout, stderr].concat()).unwrap(), status.success())
}

fn put(bin: &Path, name: &str, text: &str) {
    std::fs::write(bin.join(name), text).unwrap();
    std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_model_that_holds_and_its_configs_that_break_are_content() {
    let (said, content) = checked("", None);
    assert!(content && said.contains("CloudLimitMC: holds"), "{said}");
    assert!(!said.contains("stood still"), "{said}");
}

/// CI gives each part a runner of its own: a config in none would never be checked, and nothing would say so.
#[test]
fn every_config_is_checked_in_one_part_and_in_no_other() {
    let lines = |said: &str| said.lines().map(str::to_owned).collect::<Vec<_>>();
    let mut whole = lines(&checked("", None).0);
    whole.sort();
    assert!(whole.len() > 2, "{whole:?}");
    // One more than there are configs: the last has none, and is content.
    let of = whole.len() + 1;
    for of in [2, 3, of] {
        let mut told = Vec::new();
        for nth in 1..=of {
            let (said, content) = checked_part(&format!("{nth}/{of}"), "", None);
            assert!(content, "{said}");
            told.extend(lines(&said).into_iter().filter(|line| !line.starts_with("no config falls in")));
        }
        told.sort();
        assert_eq!(told, whole, "in {of} parts");
    }
}

#[test]
fn a_part_that_is_none_is_refused_rather_than_taken_for_all() {
    for wrong in ["", "3", "0/2", "3/2", "a/b"] {
        assert!(!checked_part(wrong, "", None).1, "{wrong}");
    }
}

/// Before, the script waited as long as such a run did, and GitHub ended the job without a word of which it was.
#[test]
fn a_java_that_never_ends_is_ended_and_named() {
    let (said, content) = checked(r#"[ "$config" != CloudLimitMC ] || exec sleep 60"#, None);
    assert!(!content, "{said}");
    assert!(said.contains("CloudLimitMC: NO ANSWER: TLC stood still 2 times"), "{said}");
    assert!(!said.contains("CloudLimitMC: FAILS"), "{said}");
}

#[test]
fn a_config_that_must_break_and_never_ends_is_not_said_to_hold() {
    let (said, content) = checked(r#"[ "$config" = CloudLimitMC ] || exec sleep 60"#, None);
    assert!(!content && said.contains("CloudLimitMC: holds"), "{said}");
    assert!(said.contains("CloudLimitMC.must-fail") && said.contains("NO ANSWER"), "{said}");
    assert!(!said.contains("lost its teeth"), "{said}");
}

#[test]
fn a_run_that_stands_still_once_is_started_again() {
    let (said, content) = checked(r#"! mkdir "$STATE/$config" 2>/dev/null || exec sleep 60"#, None);
    assert!(content && said.contains("CloudLimitMC: holds"), "{said}");
    assert!(said.contains("CloudLimitMC: TLC stood still for 2 s and was ended"), "{said}");
}

/// A large model takes its time: `ps` says that it works.
#[test]
fn a_run_that_works_on_is_left_alone_however_long_it_takes() {
    let works =
        "#!/bin/sh\necho x >>\"$STATE/looks\"\necho \"00:00:$(wc -l <\"$STATE/looks\" | tr -d ' ')\"\n";
    let (said, content) = checked(r#"[ "$config" != CloudLimitMC ] || sleep 7"#, Some(works));
    assert!(content && !said.contains("stood still"), "{said}");
}
