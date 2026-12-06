use super::*;

#[test]
fn reads_where_a_versions_tarball_is_and_its_programs() {
    let doc = br#"{"version":"9.15.0","bin":{"pnpm":"bin/pnpm.cjs","pnpx":"bin/pnpx.cjs"},
        "dist":{"tarball":"https://registry.npmjs.org/pnpm/-/pnpm-9.15.0.tgz","integrity":"sha512-abc"}}"#;
    let published = read(doc, "pnpm").unwrap();
    assert_eq!(published.version, Version::new(9, 15, 0));
    assert_eq!(published.tarball, "https://registry.npmjs.org/pnpm/-/pnpm-9.15.0.tgz");
    assert_eq!(published.integrity.as_deref(), Some("sha512-abc"));
    assert_eq!(published.bin.len(), 2);
    let one = read(br#"{"version":"1.0.0","bin":"cli.js","dist":{"tarball":"t"}}"#, "@scope/tool").unwrap();
    assert_eq!(one.bin, [("tool".to_owned(), "cli.js".to_owned())]);
    assert!(read(br#"{"version":"latest","dist":{"tarball":"t"}}"#, "x").is_err());
    assert!(read(br#"{"version":"1.0.0"}"#, "x").is_err());
}

#[test]
fn holds_a_pin_by_any_sha2_and_leaves_other_algorithms_to_the_registry() {
    let kept = hashes(b"tarball");
    assert!(kept.iter().all(|hash| pin_holds(hash, &kept)));
    assert!(pin_holds(&kept[3].to_uppercase().replace("SHA512.", "sha512."), &kept));
    assert!(!pin_holds(&format!("sha512.{}", "0".repeat(128)), &kept));
    assert!(pin_holds("sha1.da39a3ee5e6b4b0d3255bfef95601890afd80709", &kept));
}

#[test]
fn holds_a_tarball_to_any_of_its_integrity_hashes_and_none_without_one() {
    let sha512 = format!("sha512-{}", base64::engine::general_purpose::STANDARD.encode(Sha512::digest(b"t")));
    assert!(integrity_holds(Some(&sha512), b"t"));
    assert!(integrity_holds(Some(&format!("sha1-abc {sha512}")), b"t"));
    assert!(!integrity_holds(Some(&sha512), b"u"));
    assert!(!integrity_holds(None, b"t"));
}

#[test]
fn links_only_programs_that_stay_inside_the_package() {
    let folder = weft_testkit::TempDir::new("packages-link");
    std::fs::create_dir_all(folder.path().join("package/bin")).unwrap();
    std::fs::write(folder.path().join("package/bin/tool.js"), "tool").unwrap();
    let bin = [
        ("tool".to_owned(), "bin/tool.js".to_owned()),
        ("../escape".to_owned(), "bin/tool.js".to_owned()),
        ("up".to_owned(), "../../etc/passwd".to_owned()),
        ("missing".to_owned(), "bin/none.js".to_owned()),
    ];
    link(folder.path(), &bin).unwrap();
    let made: Vec<String> = std::fs::read_dir(folder.path().join("bin"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(made, ["tool"]);
}
