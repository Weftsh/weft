use weft_testkit::TempDir;

use super::noted;

#[test]
fn a_step_that_waited_in_vain_says_what_the_agent_did_with_the_release() {
    let releases = TempDir::new("features-noted");
    let at = |name: &str| releases.path().join(name);
    std::os::unix::fs::symlink("1.3.0", at("current")).unwrap();
    assert_eq!(
        noted(releases.path()),
        "`current` points to 1.3.0, there is no `trial` and there is no `went-back`"
    );

    std::fs::write(at("trial"), "1.4.0\n0\n").unwrap();
    std::fs::write(at("went-back"), "1.4.0\nit did not start\n").unwrap();
    assert_eq!(
        noted(releases.path()),
        r#"`current` points to 1.3.0, `trial` says "1.4.0\n0\n" and `went-back` says "1.4.0\nit did not start\n""#
    );
}
