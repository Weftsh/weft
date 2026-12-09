use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use weft_domain::{Arch, ProgramAsk, ProgramVersion, SiteProgram, Version};
use weft_ports::ToolchainError;
use weft_testkit::TempDir;

use super::pins;
use crate::ServerToolchains;
use crate::mirror::{Mirror, flat_tar_gz, hex};

/// A server's toolchains over a folder laid out as GitHub's releases and API: what each case publishes there by hand.
struct GitHub {
    folder: TempDir,
    kept: TempDir,
    toolchains: ServerToolchains,
}

impl GitHub {
    fn new() -> Self {
        let folder = TempDir::new("toolchains-github");
        let kept = TempDir::new("toolchains-kept");
        let registry = Mirror::new(folder.path()).unwrap().registry();
        let downloads = format!("file://{}", folder.path().join("github").display());
        let api = format!("file://{}", folder.path().join("github-api").display());
        let toolchains = ServerToolchains::new(kept.path().join("toolchains"), None, &registry, None)
            .unwrap()
            .with_github(&downloads, &api);
        Self { folder, kept, toolchains }
    }

    fn release(&self, release: ProgramVersion) -> PathBuf {
        let folder =
            self.folder.path().join("github").join(release.program.repository()).join("releases/download");
        let folder = folder.join(format!("v{}", release.version));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Publishes `archive` as `file` in Hugo's `release`, listed in its sums.
    fn hugo(&self, release: ProgramVersion, file: &str, archive: &[u8]) {
        let folder = self.release(release);
        std::fs::write(folder.join(file), archive).unwrap();
        let sums = format!("{}  {file}\n", hex(&Sha256::digest(archive)));
        std::fs::write(folder.join(format!("hugo_{}_checksums.txt", release.version)), sums).unwrap();
    }

    /// Publishes Zola's `release` for this server, GitHub's API answering `answer` for it.
    fn zola(&self, release: ProgramVersion, answer: &str) {
        let file = release.program.archives(release.version, self.toolchains.arch).swap_remove(0);
        let archive = flat_tar_gz(&[("zola", b"#!/bin/sh\n")]).unwrap();
        std::fs::write(self.release(release).join(file), archive).unwrap();
        let api = self.folder.path().join("github-api/repos/getzola/zola/releases/tags");
        std::fs::create_dir_all(&api).unwrap();
        std::fs::write(api.join(format!("v{}", release.version)), answer).unwrap();
    }

    fn provide(&self, program: SiteProgram, version: Version) -> Result<PathBuf, ToolchainError> {
        let (_, part) = self.toolchains.program(ProgramAsk { program, version: Some(version) })?;
        Ok(part.folder)
    }

    /// Every file the server keeps of `tool`, staging folders included.
    fn kept(&self, tool: &str) -> Vec<PathBuf> {
        fn walk(folder: &Path, found: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok) {
                let path = entry.path();
                if path.is_dir() { walk(&path, found) } else { found.push(path) }
            }
        }
        let mut found = Vec::new();
        walk(&self.kept.path().join("toolchains").join(tool), &mut found);
        found
    }
}

const HUGO: ProgramVersion = ProgramVersion { program: SiteProgram::Hugo, version: Version::new(0, 120, 0) };
const ZOLA: ProgramVersion = ProgramVersion { program: SiteProgram::Zola, version: Version::new(0, 21, 0) };

/// A tarball whose entries are built by `add`.
fn tarball(add: impl FnOnce(&mut tar::Builder<flate2::write::GzEncoder<Vec<u8>>>)) -> Vec<u8> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    add(&mut tar);
    tar.into_inner().unwrap().finish().unwrap()
}

fn entry(tar: &mut tar::Builder<flate2::write::GzEncoder<Vec<u8>>>, path: &str, contents: &[u8]) {
    let mut header = tar::Header::new_gnu();
    header.set_size(contents.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, path, contents).unwrap();
}

#[test]
fn reads_pins_skipping_comments_and_what_is_not_a_sum() {
    let sum = "A".repeat(64);
    let text = format!(
        "# Zola's archives\n{sum}  zola-v0.13.0-x86_64-unknown-linux-gnu.tar.gz  # pinned\nnot-a-sum  zola.tar.gz\n\n{}  short.tar.gz\n",
        "a".repeat(63)
    );
    let read = pins(&text);
    assert_eq!(read, [("zola-v0.13.0-x86_64-unknown-linux-gnu.tar.gz".to_owned(), "a".repeat(64))]);
}

#[test]
fn reads_every_pin_weft_carries_and_pins_vercels_default_zola() {
    let text = include_str!("zola.sums");
    let lines = text.lines().filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'));
    assert_eq!(pins(text).len(), lines.count());
    let default = SiteProgram::Zola.archives(SiteProgram::Zola.vercel_default(), Arch::X86_64);
    assert!(pins(text).iter().any(|(file, _)| default.contains(file)));
}

#[test]
fn takes_hugos_standard_build_where_its_release_has_no_extended_one() {
    let github = GitHub::new();
    let archives = SiteProgram::Hugo.archives(HUGO.version, github.toolchains.arch);
    let standard = archives.iter().find(|file| !file.contains("extended")).unwrap();
    github.hugo(HUGO, standard, &flat_tar_gz(&[("hugo", b"#!/bin/sh\necho standard\n")]).unwrap());
    let folder = github.provide(SiteProgram::Hugo, HUGO.version).unwrap();
    assert_eq!(std::fs::read_to_string(folder.join("bin/hugo")).unwrap(), "#!/bin/sh\necho standard\n");
}

#[test]
fn refuses_a_hugo_release_with_no_build_for_this_server() {
    let github = GitHub::new();
    github.hugo(HUGO, "hugo_0.120.0_darwin-universal.tar.gz", &flat_tar_gz(&[("hugo", b"")]).unwrap());
    let refused = github.provide(SiteProgram::Hugo, HUGO.version).unwrap_err();
    assert_eq!(
        refused,
        ToolchainError::NoMatch("Hugo 0.120.0 publishes no build for this server".to_owned())
    );
}

#[test]
fn takes_only_the_regular_program_at_the_archives_top() {
    let github = GitHub::new();
    let file = SiteProgram::Hugo.archives(HUGO.version, github.toolchains.arch).swap_remove(0);
    let archive = tarball(|tar| {
        entry(tar, "docs/hugo", b"a folder's");
        entry(tar, "./hugo", b"#!/bin/sh\necho top\n");
        entry(tar, "README.md", b"read me");
    });
    github.hugo(HUGO, &file, &archive);
    let folder = github.provide(SiteProgram::Hugo, HUGO.version).unwrap();
    assert_eq!(std::fs::read_to_string(folder.join("bin/hugo")).unwrap(), "#!/bin/sh\necho top\n");
    let mut taken: Vec<_> =
        github.kept("hugo").iter().map(|path| path.strip_prefix(&folder).unwrap().to_owned()).collect();
    taken.sort();
    assert!(taken.iter().all(|path| path == Path::new("bin/hugo") || !path.starts_with("bin")), "{taken:?}");
    assert!(!folder.join("docs").exists() && !folder.join("README.md").exists());
}

#[test]
fn refuses_and_keeps_nothing_of_an_archive_whose_program_is_a_link_or_in_a_folder() {
    let github = GitHub::new();
    let file = SiteProgram::Hugo.archives(HUGO.version, github.toolchains.arch).swap_remove(0);
    let archive = tarball(|tar| {
        let mut link = tar::Header::new_gnu();
        link.set_entry_type(tar::EntryType::Symlink);
        link.set_size(0);
        link.set_mode(0o777);
        tar.append_link(&mut link, "hugo", "/bin/sh").unwrap();
        entry(tar, "hugo_0.120.0/hugo", b"#!/bin/sh\n");
    });
    github.hugo(HUGO, &file, &archive);
    let refused = github.provide(SiteProgram::Hugo, HUGO.version).unwrap_err();
    assert_eq!(refused, ToolchainError::Io(format!("{file} holds no hugo program")));
    assert_eq!(github.kept("hugo"), Vec::<PathBuf>::new());
}

#[test]
fn refuses_a_zola_release_whose_answer_from_github_cannot_be_read() {
    let file = SiteProgram::Zola.archives(ZOLA.version, GitHub::new().toolchains.arch).swap_remove(0);
    let fetch = |why: &str| ToolchainError::Fetch {
        what: "Zola 0.21.0's release on GitHub".to_owned(),
        why: why.to_owned(),
    };
    let unchecked = ToolchainError::Unchecked(format!(
        "Zola 0.21.0 cannot be checked: GitHub keeps no digest of {file} and Weft pins no sum of it"
    ));
    let cases = [
        ("<html>rate limited</html>".to_owned(), fetch("GitHub's answer is not JSON")),
        (r#"{"message": "Not Found"}"#.to_owned(), fetch("GitHub's answer lists no assets")),
        (format!(r#"{{"assets": [{{"name": "{file}", "digest": "md5:abc"}}]}}"#), unchecked.clone()),
        (format!(r#"{{"assets": [{{"name": "{file}", "digest": "sha256:xyz"}}]}}"#), unchecked),
        (
            r#"{"assets": [{"name": "zola-v0.21.0-x86_64-pc-windows-msvc.zip", "digest": null}]}"#.to_owned(),
            ToolchainError::NoMatch(format!("Zola 0.21.0 publishes no build for this server ({file})")),
        ),
    ];
    for (answer, expected) in cases {
        let github = GitHub::new();
        github.zola(ZOLA, &answer);
        assert_eq!(github.provide(SiteProgram::Zola, ZOLA.version).unwrap_err(), expected, "{answer}");
        assert_eq!(github.kept("zola"), Vec::<PathBuf>::new());
    }
}

#[test]
fn checks_a_zola_release_by_githubs_digest_whatever_its_case() {
    let github = GitHub::new();
    let archive = flat_tar_gz(&[("zola", b"#!/bin/sh\n")]).unwrap();
    let file = SiteProgram::Zola.archives(ZOLA.version, github.toolchains.arch).swap_remove(0);
    let digest = hex(&Sha256::digest(&archive)).to_ascii_uppercase();
    github.zola(ZOLA, &format!(r#"{{"assets": [{{"name": "{file}", "digest": "sha256:{digest}"}}]}}"#));
    let folder = github.provide(SiteProgram::Zola, ZOLA.version).unwrap();
    assert!(folder.join("bin/zola").is_file());
}
