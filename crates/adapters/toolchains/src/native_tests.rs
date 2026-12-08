use std::os::unix::fs::symlink;

use weft_testkit::TempDir;

use super::*;
use crate::mirror::Mirror;

fn toolchains(mirror: &Mirror, kept: &TempDir) -> ServerToolchains {
    ServerToolchains::new(kept.path().join("toolchains"), None, &mirror.registry(), None).unwrap()
}

#[test]
fn reads_the_exact_version_a_package_asks_its_program_at() {
    let optional = [
        ("@pnpm/exe.linux-x64".to_owned(), "12.26.0".to_owned()),
        ("@pnpm/exe.linux-arm64".to_owned(), "^12".to_owned()),
    ];
    assert_eq!(wanted(&optional, "@pnpm/exe.linux-x64"), Some(Version::new(12, 26, 0)));
    assert_eq!(wanted(&optional, "@pnpm/exe.linux-arm64"), None);
    assert_eq!(wanted(&optional, "@pnpm/exe.darwin-arm64"), None);
}

#[test]
fn puts_nothing_through_a_link_in_pnpms_own_package() {
    let folder = TempDir::new("native-mirror");
    let kept = TempDir::new("native-kept");
    let mirror = Mirror::new(folder.path()).unwrap();
    mirror.pnpm_from_12(Version::new(12, 26, 0), "#!/bin/sh\necho 12.26.0\n", true).unwrap();
    let toolchains = toolchains(&mirror, &kept);
    let native = ManagerTool::Pnpm.native(toolchains.arch).unwrap();
    let outside = TempDir::new("native-outside");
    let staged = kept.path().join("staged");
    std::fs::create_dir_all(staged.join("package")).unwrap();
    symlink(outside.path(), staged.join("package/node_modules")).unwrap();
    let refused = toolchains.place_program(&staged, native, Version::new(12, 26, 0)).unwrap_err();
    assert!(refused.to_string().contains("has a link on its way"), "{refused}");
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn refuses_a_program_package_that_holds_no_program() {
    let folder = TempDir::new("native-mirror");
    let kept = TempDir::new("native-kept");
    let mirror = Mirror::new(folder.path()).unwrap();
    let toolchains = toolchains(&mirror, &kept);
    let native = ManagerTool::Pnpm.native(toolchains.arch).unwrap();
    let readme = [crate::mirror::File { path: "README.md", contents: b"no program", mode: 0o644 }];
    mirror.package(native, Version::new(12, 26, 0), &[], &readme, true).unwrap();
    let staged = kept.path().join("staged");
    std::fs::create_dir_all(staged.join("package")).unwrap();
    let refused = toolchains.place_program(&staged, native, Version::new(12, 26, 0)).unwrap_err();
    assert!(refused.to_string().ends_with("holds no pnpm program"), "{refused}");
    let missing = toolchains.place_program(&staged, native, Version::new(12, 27, 0)).unwrap_err();
    assert_eq!(missing.to_string(), format!("{native} 12.27.0 is not published"));
}
