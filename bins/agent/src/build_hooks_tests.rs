use std::path::Path;

use weft_adapter_frameworks::{GATSBY_HOOK, GATSBY_HOOK_SCRIPT, GATSBY_SSR, GATSBY_SSR_SCRIPT};
use weft_domain::BuildHook;
use weft_testkit::TempDir;

use super::put;

fn read(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join(path)).unwrap()
}

#[test]
fn puts_gatsbys_hook_in_the_project_and_has_gatsby_node_load_it_when_it_has_none() {
    let work = TempDir::new("weft-build-hooks");
    let dir = work.path().join("apps/site");
    std::fs::create_dir_all(&dir).unwrap();
    put(BuildHook::Gatsby, work.path(), &dir).unwrap();
    assert_eq!(read(&dir, GATSBY_HOOK), GATSBY_HOOK_SCRIPT);
    assert_eq!(read(&dir, GATSBY_SSR), GATSBY_SSR_SCRIPT);
    assert!(
        read(&dir, "gatsby-node.js").ends_with("\nmodule.exports = require('./.weft/gatsby-hook.cjs');\n")
    );
    assert!(!work.path().join(".weft").exists(), "nothing goes above the project's folder");
}

#[test]
fn wraps_the_projects_own_gatsby_node_keeping_it_beside_the_wrapper() {
    for (file, backup) in [
        ("gatsby-node.ts", "gatsby-node.ts.__weft_backup__.ts"),
        ("gatsby-node.mjs", "gatsby-node.mjs.__weft_backup__.mjs"),
        ("gatsby-node.js", "gatsby-node.js.__weft_backup__.js"),
    ] {
        let work = TempDir::new("weft-build-hooks");
        std::fs::write(work.path().join(file), "// the project's own\n").unwrap();
        put(BuildHook::Gatsby, work.path(), work.path()).unwrap();
        assert_eq!(read(work.path(), backup), "// the project's own\n", "{file}");
        let wrapper = read(work.path(), file);
        assert!(wrapper.contains(backup) && wrapper.contains("./.weft/gatsby-hook.cjs"), "{file}: {wrapper}");
        // A build that runs again (a retry in the same folder) keeps the project's own, never the wrapper.
        put(BuildHook::Gatsby, work.path(), work.path()).unwrap();
        assert_eq!(read(work.path(), backup), "// the project's own\n", "{file}");
    }
}

#[test]
fn takes_the_first_gatsby_node_as_vercel_does() {
    let work = TempDir::new("weft-build-hooks");
    std::fs::write(work.path().join("gatsby-node.js"), "// js\n").unwrap();
    std::fs::write(work.path().join("gatsby-node.ts"), "// ts\n").unwrap();
    put(BuildHook::Gatsby, work.path(), work.path()).unwrap();
    assert_eq!(read(work.path(), "gatsby-node.ts.__weft_backup__.ts"), "// ts\n");
    assert_eq!(read(work.path(), "gatsby-node.js"), "// js\n", "the others are left as they are");
}

#[test]
fn writes_nothing_through_a_link_the_repository_left() {
    let work = TempDir::new("weft-build-hooks");
    let elsewhere = TempDir::new("weft-build-hooks-elsewhere");
    std::os::unix::fs::symlink(elsewhere.path(), work.path().join(".weft")).unwrap();
    let refused = put(BuildHook::Gatsby, work.path(), work.path()).unwrap_err();
    assert!(refused.starts_with("could not put Gatsby's build hook in place"), "{refused}");
    assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
}

#[test]
fn moves_a_gatsby_node_that_is_a_link_as_itself() {
    let work = TempDir::new("weft-build-hooks");
    let elsewhere = TempDir::new("weft-build-hooks-elsewhere");
    let target = elsewhere.path().join("gatsby-node.js");
    std::fs::write(&target, "// elsewhere\n").unwrap();
    std::os::unix::fs::symlink(&target, work.path().join("gatsby-node.js")).unwrap();
    put(BuildHook::Gatsby, work.path(), work.path()).unwrap();
    let backup = work.path().join("gatsby-node.js.__weft_backup__.js");
    assert!(std::fs::symlink_metadata(&backup).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "// elsewhere\n", "what it led to is untouched");
    assert!(!std::fs::symlink_metadata(work.path().join("gatsby-node.js")).unwrap().file_type().is_symlink());
}
