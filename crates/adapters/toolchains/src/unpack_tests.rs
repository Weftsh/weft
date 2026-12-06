use std::os::unix::fs::PermissionsExt;

use weft_testkit::TempDir;

use super::*;
use crate::mirror::{File, tar_gz};

fn tarball(entries: &[(&str, tar::EntryType, &str)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (path, kind, contents) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(*kind);
        header.set_mode(0o644);
        if *kind == EntryType::Symlink || *kind == EntryType::Link {
            header.set_size(0);
            tar.append_link(&mut header, path, contents).unwrap();
        } else {
            header.set_size(contents.len() as u64);
            header.set_cksum();
            tar.append_data(&mut header, path, contents.as_bytes()).unwrap();
        }
    }
    tar.into_inner().unwrap().finish().unwrap()
}

#[test]
fn unpacks_without_the_folder_every_entry_is_in() {
    let into = TempDir::new("unpack-plain");
    let files = [
        File { path: "bin/node", contents: b"#!/bin/sh\n", mode: 0o700 },
        File { path: "lib/node_modules/npm/index.js", contents: b"npm", mode: 0o600 },
    ];
    unpack(&tar_gz("node-v22.11.0-linux-x64", &files).unwrap(), &into.path().join("n"), "node").unwrap();
    let mode = |path: &str| {
        std::fs::metadata(into.path().join("n").join(path)).unwrap().permissions().mode() & 0o777
    };
    assert_eq!(mode("bin/node"), 0o755);
    assert_eq!(mode("lib/node_modules/npm/index.js"), 0o644);
    assert_eq!(mode("lib"), 0o755);
}

#[test]
fn keeps_links_inside_and_copies_hard_links() {
    let into = TempDir::new("unpack-links");
    let archive = tarball(&[
        ("top/lib/cli.js", EntryType::Regular, "cli"),
        ("top/bin/npm", EntryType::Symlink, "../lib/cli.js"),
        ("top/bin/npx", EntryType::Link, "top/lib/cli.js"),
    ]);
    unpack(&archive, into.path(), "links").unwrap();
    assert_eq!(std::fs::read_link(into.path().join("bin/npm")).unwrap(), Path::new("../lib/cli.js"));
    assert_eq!(std::fs::read_to_string(into.path().join("bin/npm")).unwrap(), "cli");
    assert_eq!(std::fs::read_to_string(into.path().join("bin/npx")).unwrap(), "cli");
}

#[test]
fn never_writes_through_a_link_in_the_archive() {
    let into = TempDir::new("unpack-escape");
    let outside = TempDir::new("unpack-outside");
    let archive = tarball(&[
        ("top/out", EntryType::Symlink, outside.path().to_str().unwrap()),
        ("top/out/planted", EntryType::Regular, "planted"),
    ]);
    let refused = unpack(&archive, &into.path().join("x"), "escape").unwrap_err();
    assert!(refused.to_string().contains("out/planted is under a link"), "{refused}");
    assert!(!outside.path().join("planted").exists());
}

#[test]
fn reads_one_file_out_of_an_archive() {
    let files = [File { path: "bin/yarn.js", contents: b"yarn", mode: 0o644 }];
    let archive = tar_gz("package", &files).unwrap();
    assert_eq!(file_in(&archive, "bin/yarn.js").as_deref(), Some(&b"yarn"[..]));
    assert_eq!(file_in(&archive, "bin/none.js"), None);
}
