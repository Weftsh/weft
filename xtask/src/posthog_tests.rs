use std::path::Path;

use super::{key_ok, key_problem, shape};

/// The malformed `WEFT_POSTHOG_KEY` that once baked into weft.sh and made every `$pageview` 401.
const MALFORMED_FIXTURE: &str = "ls: cannot access '/tmp/.phk': No such file or directory\nphc_nThDars5abQiqgHtymF4RGqU7HZKsGCUmmrtwGvFC9Uw";

const VALID: &str = "phc_nThDars5abQiqgHtymF4RGqU7HZKsGCUmmrtwGvFC9Uw";

#[test]
fn accepts_a_well_formed_phc_key() {
    assert!(key_ok(VALID), "{VALID}");
    assert_eq!(key_problem(VALID), None);
}

#[test]
fn refuses_an_empty_key() {
    assert!(!key_ok(""));
    assert_eq!(key_problem(""), Some("empty"));
}

#[test]
fn refuses_the_malformed_secret_fixture_that_broke_weft_sh_pageviews() {
    assert!(!key_ok(MALFORMED_FIXTURE));
    let why = key_problem(MALFORMED_FIXTURE).expect("malformed key must be refused");
    assert!(
        why.contains("whitespace") || why.contains("shell error") || why.contains("does not match"),
        "{why}"
    );
}

#[test]
fn refuses_whitespace_and_short_or_wrong_prefix_keys() {
    for bad in [
        "phc_short",
        "phc_nThDars5abQiqgHtymF4RGqU7HZKsGCUmmrtwGvFC9Uw ",
        " phc_nThDars5abQiqgHtymF4RGqU7HZKsGCUmmrtwGvFC9Uw",
        "pk_nThDars5abQiqgHtymF4RGqU7HZKsGCUmmrtwGvFC9Uw",
        "phc_nThDars5abQiqgHtymF4RGqU7HZKsGCUmmrtwGvFC9Uw\n",
    ] {
        assert!(!key_ok(bad), "{bad:?}");
        assert!(key_problem(bad).is_some(), "{bad:?}");
    }
}

#[test]
fn shell_validator_agrees_on_valid_empty_and_malformed_fixture() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/deploy/posthog-key.sh");
    assert!(script.is_file(), "{}", script.display());

    let run = |key: &str| {
        std::process::Command::new("bash")
            .arg(&script)
            .arg("validate")
            .arg(key)
            .output()
            .expect("run posthog-key.sh validate")
    };

    assert!(run(VALID).status.success(), "valid key must pass the shell validator");
    assert!(!run("").status.success(), "empty key must fail the shell validator");
    assert!(!run(MALFORMED_FIXTURE).status.success(), "malformed fixture must fail the shell validator");
}

#[test]
fn static_gates_pass_on_the_repo() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert_eq!(shape(&root), Vec::<String>::new());
}
