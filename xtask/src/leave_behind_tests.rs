use super::clean;

/// What Playwright writes of a failed step: a call the operator made, with the token it made it with, and the page as
/// it was, which may show a key.
#[test]
fn a_file_with_a_key_goes_and_the_others_stay() {
    let hex = "0123456789abcdef".repeat(4);
    let dir = std::env::temp_dir().join(format!("weft-xtask-leave-behind-{}", std::process::id()));
    let kept = dir.join("shard-1/a-scenario");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("error-context.md"), "Error: page.setViewportSize: Test timeout of 30000ms")
        .unwrap();
    std::fs::write(
        kept.join("call.md"),
        format!("  - → GET /v1/servers\n    - authorization: Bearer {hex}\n"),
    )
    .unwrap();
    std::fs::write(kept.join("page.md"), format!("- code: {}{hex}", concat!("wb", "t_"))).unwrap();
    std::fs::write(dir.join("elsewhere"), "not in the folder").unwrap();
    std::os::unix::fs::symlink(dir.join("elsewhere"), kept.join("link.md")).unwrap();

    let cleaned = clean(&dir, Some("shard-1"));
    let left: Vec<_> = std::fs::read_dir(&kept).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    let not_followed = dir.join("elsewhere").exists();
    std::fs::remove_dir_all(&dir).unwrap();
    cleaned.unwrap();
    assert_eq!(left, ["error-context.md"]);
    assert!(not_followed);
}

#[test]
fn a_job_that_failed_before_it_wrote_anything_leaves_nothing() {
    clean(&std::env::temp_dir(), Some("weft-xtask-no-such-folder")).unwrap();
}
