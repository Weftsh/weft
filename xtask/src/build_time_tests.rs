use super::*;

#[test]
fn a_tree_a_tenth_slower_or_less_passes() {
    assert_eq!(verdict(&[200.0], &[220.0]), Verdict::Within);
    assert_eq!(verdict(&[200.0], &[150.0]), Verdict::Within);
}

#[test]
fn a_tree_more_than_a_tenth_slower_is_over() {
    assert_eq!(verdict(&[200.0], &[221.0]), Verdict::Over);
}

#[test]
fn several_measurements_are_judged_by_their_sums() {
    // One slow run of the tree beside one fast one is within the line once both are counted.
    assert_eq!(verdict(&[200.0, 200.0], &[230.0, 200.0]), Verdict::Within);
    assert_eq!(verdict(&[200.0, 200.0], &[230.0, 230.0]), Verdict::Over);
}

#[test]
fn says_how_much_slower_or_faster_the_tree_built() {
    assert!((growth(&[200.0], &[230.0]) - 0.15).abs() < 1e-9);
    assert!((growth(&[200.0], &[180.0]) + 0.10).abs() < 1e-9);
}

#[test]
fn a_base_that_took_no_time_judges_nothing() {
    assert_eq!(verdict(&[], &[10.0]), Verdict::Within);
    assert_eq!(verdict(&[0.0], &[10.0]), Verdict::Within);
}

#[test]
fn reads_the_sign_offs_a_change_carries() {
    let log = "Add a crate\n\nWhy it is worth it.\n\nBuild-time-signed-off-by: Ada (the new crate is the agent's)\n\
               Co-Authored-By: someone\n\x1e\
               Another commit\n\nbuild-time-signed-off-by:   Grace  \n\x1e";
    assert_eq!(sign_offs(log), ["Ada (the new crate is the agent's)", "Grace"]);
}

#[test]
fn a_sign_off_named_mid_line_or_left_empty_counts_for_nothing() {
    let log = "Say that Build-time-signed-off-by: is needed\n\nBuild-time-signed-off-by:\nBuild-time-signed-off-by:   \n";
    assert!(sign_offs(log).is_empty());
}

#[test]
fn a_pull_request_counts_only_its_label() {
    let log = "Build-time-signed-off-by: the author themselves\n";
    assert_eq!(signed_off(log, Some("the label"), Source::PullRequest), Some("the label".to_owned()));
    assert_eq!(signed_off(log, None, Source::PullRequest), None);
    assert_eq!(
        signed_off(log, None, Source::Push),
        Some("Build-time-signed-off-by: the author themselves".to_owned())
    );
}

#[test]
fn the_commands_build_sees_none_of_the_toolchain_this_run_was_started_with() {
    // Each tree builds with the toolchain its own rust-toolchain.toml pins: rustup's proxy reads it, unless the
    // variables `cargo xtask` was started with name the toolchain it was started on.
    for name in ["RUSTUP_TOOLCHAIN", "CARGO", "RUSTC", "RUSTC_WRAPPER", "CARGO_TARGET_DIR"] {
        assert!(INHERITED.contains(&name), "{name} reaches the build");
    }
}
