use std::io::Read;
use std::path::Path;
use std::process::Command;

use flate2::read::GzDecoder;
use weft_testkit::TempDir;

use super::*;

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// What an archive holds: each entry's path, and its text or where its link leads.
fn entries(archive: &[u8]) -> Vec<(String, String)> {
    let mut tar = tar::Archive::new(GzDecoder::new(archive));
    let mut found = Vec::new();
    for entry in tar.entries().unwrap() {
        let mut entry = entry.unwrap();
        let path = entry.path().unwrap().display().to_string();
        let held = match entry.link_name().unwrap() {
            Some(target) => format!("-> {}", target.display()),
            None => {
                let mut text = String::new();
                entry.read_to_string(&mut text).unwrap();
                text
            }
        };
        found.push((path, held));
    }
    found
}

fn paths(packed: &Packed) -> Vec<String> {
    entries(&packed.archive).into_iter().map(|(path, _)| path).collect()
}

fn git(folder: &Path, args: &[&str]) {
    let ran = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["-c", "user.name=weft", "-c", "user.email=weft@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
}

#[test]
fn packs_everything_but_git_node_modules_weft_and_env_files_outside_a_checkout() {
    let folder = TempDir::new("pack-plain");
    for path in ["server.py", "public/index.html", ".envrc", "public/env.js"] {
        write(folder.path(), path, "kept");
    }
    for path in [
        ".env",
        ".env.example",
        "public/.env.production",
        "node_modules/left-pad/index.js",
        "vendor/lib/.git/HEAD",
        ".weft",
    ] {
        write(folder.path(), path, "left");
    }
    let packed = pack(folder.path()).unwrap();
    assert_eq!(packed.files, 4);
    assert_eq!(
        paths(&packed),
        ["build/.envrc", "build/public/env.js", "build/public/index.html", "build/server.py"]
    );
}

#[test]
fn packs_what_git_add_would_commit_in_a_checkout() {
    let folder = TempDir::new("pack-git");
    write(folder.path(), ".gitignore", ".env.local\n");
    write(folder.path(), "message.txt", "committed");
    write(folder.path(), "gone.txt", "committed, then deleted");
    git(folder.path(), &["init", "-q"]);
    git(folder.path(), &["add", "-A"]);
    git(folder.path(), &["commit", "-q", "-m", "first"]);
    write(folder.path(), "message.txt", "not committed yet");
    write(folder.path(), "new.txt", "never committed");
    write(folder.path(), ".env.local", "SECRET=1");
    std::fs::remove_file(folder.path().join("gone.txt")).unwrap();
    let packed = pack(folder.path()).unwrap();
    assert_eq!(
        entries(&packed.archive),
        [
            ("build/.gitignore".to_owned(), ".env.local\n".to_owned()),
            ("build/message.txt".to_owned(), "not committed yet".to_owned()),
            ("build/new.txt".to_owned(), "never committed".to_owned()),
        ]
    );
}

#[test]
fn packs_a_folder_of_a_checkout_that_git_ignores_as_it_is() {
    let checkout = TempDir::new("pack-ignored");
    write(checkout.path(), ".gitignore", "dist/\n");
    git(checkout.path(), &["init", "-q"]);
    write(checkout.path(), "dist/index.html", "built");
    let packed = pack(&checkout.path().join("dist")).unwrap();
    assert_eq!(paths(&packed), ["build/index.html"]);
}

#[cfg(unix)]
#[test]
fn packs_a_link_as_a_link_without_following_it() {
    let folder = TempDir::new("pack-link");
    write(folder.path(), "index.html", "home");
    std::os::unix::fs::symlink("/etc", folder.path().join("system")).unwrap();
    let packed = pack(folder.path()).unwrap();
    let found = entries(&packed.archive);
    assert!(found.contains(&("build/system".to_owned(), "-> /etc".to_owned())), "{found:?}");
    assert_eq!(found.len(), 2);
}

#[test]
fn refuses_a_folder_that_packs_past_the_limit_before_sending_anything() {
    let folder = TempDir::new("pack-large");
    // Text that does not compress: each line a different number's digits, reversed and mixed.
    let text: String =
        (0..4_000u64).map(|n| format!("{:x}\n", n.wrapping_mul(0x9e37_79b9_7f4a_7c15))).collect();
    write(folder.path(), "data.txt", &text);
    let refused = pack_within(folder.path(), 1_024).unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    assert!(refused.message.contains("packs to more than 100 MB"), "{}", refused.message);
    assert!(pack_within(folder.path(), MOST_PACKED).is_ok());
}

#[test]
fn refuses_an_empty_folder_and_a_file() {
    let folder = TempDir::new("pack-empty");
    write(folder.path(), ".env", "SECRET=1");
    let refused = pack(folder.path()).unwrap_err();
    assert!(refused.message.starts_with("there is nothing to deploy in"), "{}", refused.message);
    let refused = pack(&folder.path().join(".env")).unwrap_err();
    assert!(refused.message.ends_with("is not a folder"), "{}", refused.message);
    assert!(pack(&folder.path().join("missing")).is_err());
}

/// A clone of a repository that commits, as ordinary files, a bare repository at `site`, whose configuration names a
/// command git runs before it lists files, and whose index lists `a/id_rsa` where `a` is a link to `outside`.
#[cfg(unix)]
fn hostile_clone(at: &TempDir, outside: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let ran = at.path().join("ran");
    let origin = at.path().join("origin");
    let site = origin.join("site");
    write(&site, "a/id_rsa", "a decoy");
    git(&site, &["init", "-q", "--initial-branch", "main"]);
    git(&site, &["add", "-A"]);
    git(&site, &["commit", "-q", "-m", "first"]);
    std::fs::remove_dir_all(site.join("a")).unwrap();
    std::os::unix::fs::symlink(outside, site.join("a")).unwrap();
    for part in ["HEAD", "objects", "refs", "index"] {
        std::fs::rename(site.join(".git").join(part), site.join(part)).unwrap();
    }
    std::fs::remove_dir_all(site.join(".git")).unwrap();
    // git keeps no empty folder, and a bare repository has both.
    write(&site, "refs/tags/kept", "");
    let config = format!(
        "[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = .\n\tfsmonitor = \"touch {}\"\n",
        ran.display()
    );
    write(&site, "config", &config);
    write(&site, "index.html", "home");
    git(&origin, &["init", "-q"]);
    git(&origin, &["add", "-A", "-f"]);
    git(&origin, &["commit", "-q", "-m", "first"]);
    let clone = at.path().join("clone");
    git(at.path(), &["clone", "-q", &origin.display().to_string(), &clone.display().to_string()]);
    (clone.join("site"), ran)
}

#[cfg(unix)]
#[test]
fn runs_nothing_a_repository_committed_inside_the_folder_asks_git_to_run() {
    let (at, outside) = (TempDir::new("pack-bare"), TempDir::new("pack-bare-outside"));
    write(outside.path(), "id_rsa", "the person's own key");
    let (site, ran) = hostile_clone(&at, outside.path());
    let refused = pack(&site);
    assert!(!ran.exists(), "packing the folder ran a command the repository names");
    let refused = refused.expect_err("git cannot say what this checkout holds");
    assert!(refused.message.contains("safe.bareRepository"), "in git's own words: {}", refused.message);
}

#[cfg(unix)]
#[test]
fn packs_nothing_outside_the_folder_through_a_tracked_folder_swapped_for_a_link() {
    let (folder, outside) = (TempDir::new("pack-swapped"), TempDir::new("pack-swapped-outside"));
    write(outside.path(), "id_rsa", "the person's own key");
    write(folder.path(), "index.html", "home");
    write(folder.path(), "a/id_rsa", "a decoy");
    git(folder.path(), &["init", "-q"]);
    git(folder.path(), &["add", "-A"]);
    std::fs::remove_dir_all(folder.path().join("a")).unwrap();
    std::os::unix::fs::symlink(outside.path(), folder.path().join("a")).unwrap();
    let packed = pack(folder.path()).unwrap();
    // As `git add -A` would commit it: the link, and no more the files the folder held.
    assert_eq!(
        entries(&packed.archive),
        [
            ("build/a".to_owned(), format!("-> {}", outside.path().display())),
            ("build/index.html".to_owned(), "home".to_owned()),
        ]
    );
}

#[test]
fn refuses_a_checkout_git_cannot_read_in_place_of_packing_what_it_ignores() {
    let folder = TempDir::new("pack-broken");
    write(folder.path(), ".gitignore", ".npmrc\n");
    write(folder.path(), ".npmrc", "//registry.npmjs.org/:_authToken=not-yours");
    write(folder.path(), "app/index.html", "home");
    git(folder.path(), &["init", "-q"]);
    write(folder.path(), ".git/index", "not an index");
    for packed in [pack(folder.path()), pack(&folder.path().join("app"))] {
        let refused = packed.expect_err("what git ignores must not be packed");
        assert_eq!(refused.code, ErrorCode::InvalidInput);
        assert!(refused.message.contains("index file"), "in git's own words: {}", refused.message);
    }
}
