use super::*;

/// A Mac's temporary directory is a link, and cargo says where a package is without it: every test that made a workspace
/// there was told `one lives outside the workspace`.
#[test]
fn finds_a_package_in_its_folder_when_the_workspace_is_reached_through_a_link() {
    let dir = std::env::temp_dir().join(format!("weft-xtask-metadata-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(dir.join("real/crates/one/src")).unwrap();
    let write = |file: &str, text: &str| std::fs::write(dir.join("real").join(file), text).unwrap();
    write("Cargo.toml", "[workspace]\nmembers = [\"crates/one\"]\nresolver = \"2\"\n");
    write("crates/one/Cargo.toml", "[package]\nname = \"one\"\nversion = \"0.0.0\"\nedition = \"2021\"\n");
    write("crates/one/src/lib.rs", "");
    std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
    let found = workspace_packages(&dir.join("link")).map_err(|error| error.to_string());
    std::fs::remove_dir_all(&dir).unwrap();
    let found: Vec<(String, String)> =
        found.unwrap().into_iter().map(|package| (package.name, package.dir)).collect();
    assert_eq!(found, [("one".to_owned(), "crates/one".to_owned())]);
}
