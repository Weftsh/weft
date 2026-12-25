//! What a team's servers keep in its bucket to be run, or built from, again (decision 0227): a revision's build
//! (decision 0046), what a project's builds keep for the next one (decision 0079), and the list of the files a
//! revision's app cached (decision 0106).
//!
//! Every server of a team can write anywhere in its bucket, one that was taken or removed among them, so what is read
//! back counts only as what the control plane sealed: its signature over which object this is, and the size and digest
//! of what it holds. The control plane seals only for a server that builds or runs that app, so no other server, and
//! nothing else that holds the bucket's key, can say what a build is.

use crate::build_cache::CacheKind;
use crate::env::EnvTarget;
use crate::ids::{ProjectId, RevisionId};
use crate::storage::{BucketArea, ObjectKey};

/// One object of those, by what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptObject {
    /// A revision's build, and what was built.
    Build { project: ProjectId, revision: RevisionId },
    /// What a project's production builds, or its previews', keep for the next.
    BuildCache { project: ProjectId, kind: CacheKind },
    /// The files a revision's app cached, each with its digest.
    AppCaches { area: CacheArea, project: ProjectId, revision: RevisionId },
}

/// Where the bucket keeps an app's caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CacheArea {
    /// Optimised images.
    Images,
    /// Pages and answers rendered again.
    Pages,
}

impl CacheArea {
    pub const ALL: [Self; 2] = [Self::Images, Self::Pages];

    pub const fn bucket(self) -> BucketArea {
        match self {
            Self::Images => BucketArea::ImageCache,
            Self::Pages => BucketArea::Isr,
        }
    }
}

/// What an object holds: its bytes' SHA-256, in 64 lowercase hexadecimal digits, and how many there are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    sha256: String,
    bytes: u64,
}

impl Contents {
    /// None where `sha256` is not one.
    pub fn new(sha256: &str, bytes: u64) -> Option<Self> {
        let digest = sha256.len() == 64
            && sha256.bytes().all(|digit| digit.is_ascii_digit() || (b'a'..=b'f').contains(&digit));
        digest.then(|| Self { sha256: sha256.to_owned(), bytes })
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub const fn bytes(&self) -> u64 {
        self.bytes
    }
}

/// The list of an app's cached files, in the folder they are in.
const LIST: &str = "manifest.json";

impl KeptObject {
    /// All the bucket holds of `revision` alone: its build, and what its app cached.
    pub fn each_of(project: &ProjectId, revision: &RevisionId) -> [Self; 3] {
        let caches = |area| Self::AppCaches { area, project: project.clone(), revision: revision.clone() };
        let [images, pages] = CacheArea::ALL.map(caches);
        [Self::Build { project: project.clone(), revision: revision.clone() }, images, pages]
    }

    /// The folder an app's cached files are in with their list, to its last `/`, so that no other revision's begins
    /// with it; none for what is one object.
    pub fn folder(&self) -> Option<String> {
        let key = self.key();
        matches!(self, Self::AppCaches { .. }).then(|| key.as_str().trim_end_matches(LIST).to_owned())
    }

    /// Where the bucket keeps it.
    pub fn key(&self) -> ObjectKey {
        // An id is a segment as it is, and the longest of these is well within a key's length.
        ObjectKey::trusted(match self {
            Self::Build { project, revision } => {
                format!("{}{project}/{revision}.tar.gz", BucketArea::Images.prefix())
            }
            Self::BuildCache { project, kind } => {
                format!("{}{project}/{}.tar.gz", BucketArea::Cache.prefix(), kind.name())
            }
            Self::AppCaches { area, project, revision } => {
                format!("{}{project}/{revision}/{LIST}", area.bucket().prefix())
            }
        })
    }

    /// The object kept at `key`; none where it is not one of these.
    pub fn at(key: &str) -> Option<Self> {
        let (area, path) = key.split_once('/')?;
        let (project, path) = path.split_once('/')?;
        let project = ProjectId::parse(project).ok()?;
        let revision = |name: &str| RevisionId::parse(name).ok();
        let in_area = |bucket: BucketArea| bucket.prefix().trim_end_matches('/') == area;
        if in_area(BucketArea::Images) {
            return Some(Self::Build { project, revision: revision(path.strip_suffix(".tar.gz")?)? });
        }
        if in_area(BucketArea::Cache) {
            let name = path.strip_suffix(".tar.gz")?;
            let kind =
                [CacheKind::Production, CacheKind::Previews].into_iter().find(|kind| kind.name() == name)?;
            return Some(Self::BuildCache { project, kind });
        }
        let area = CacheArea::ALL.into_iter().find(|kept| in_area(kept.bucket()))?;
        Some(Self::AppCaches {
            area,
            project,
            revision: revision(path.strip_suffix(LIST)?.strip_suffix('/')?)?,
        })
    }

    pub const fn project(&self) -> &ProjectId {
        match self {
            Self::Build { project, .. }
            | Self::BuildCache { project, .. }
            | Self::AppCaches { project, .. } => project,
        }
    }

    /// Whose it is: a revision's, or that of every build for one environment.
    pub const fn of(&self) -> Whose<'_> {
        match self {
            Self::Build { revision, .. } | Self::AppCaches { revision, .. } => Whose::Revision(revision),
            Self::BuildCache { kind: CacheKind::Production, .. } => Whose::Builds(EnvTarget::Production),
            Self::BuildCache { kind: CacheKind::Previews, .. } => Whose::Builds(EnvTarget::Preview),
        }
    }

    /// What the control plane signs to seal it as holding `contents`. Nothing else it signs starts so: a grant is a
    /// JSON object.
    pub fn sealed(&self, contents: &Contents) -> Vec<u8> {
        format!("weft kept object v1\n{}\n{}\n{}", self.key(), contents.sha256, contents.bytes).into_bytes()
    }
}

/// What a kept object belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose<'a> {
    Revision(&'a RevisionId),
    Builds(EnvTarget),
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn each() -> [(KeptObject, &'static str); 5] {
        let project = ProjectId::parse("prj_1").unwrap();
        let revision = RevisionId::parse("rev_1").unwrap();
        let cache = |kind| KeptObject::BuildCache { project: project.clone(), kind };
        let app = |area| KeptObject::AppCaches { area, project: project.clone(), revision: revision.clone() };
        [
            (
                KeptObject::Build { project: project.clone(), revision: revision.clone() },
                "images/prj_1/rev_1.tar.gz",
            ),
            (cache(CacheKind::Production), "cache/prj_1/production.tar.gz"),
            (cache(CacheKind::Previews), "cache/prj_1/previews.tar.gz"),
            (app(CacheArea::Images), "image-cache/prj_1/rev_1/manifest.json"),
            (app(CacheArea::Pages), "isr/prj_1/rev_1/manifest.json"),
        ]
    }

    #[test]
    fn keeps_each_object_at_a_key_of_its_own_and_reads_it_back_from_it() {
        for (object, key) in each() {
            assert_eq!(object.key().as_str(), key);
            assert_eq!(ObjectKey::parse(key).unwrap(), object.key(), "a key the store takes");
            assert_eq!(KeptObject::at(key), Some(object));
        }
        for other in [
            "images/prj_1/rev_1.zip",
            "images/prj_1/a/b.tar.gz",
            "images/prj_1",
            "cache/prj_1/other.tar.gz",
            "isr/prj_1/rev_1/app/page.js",
            "isr/prj_1/../manifest.json",
            "blobs/prj_1/manifest.json",
            "snapshots/prj_1/rev_1.tar.gz",
            "",
        ] {
            assert_eq!(KeptObject::at(other), None, "{other}");
        }
    }

    #[test]
    fn a_revisions_own_are_its_build_and_the_folders_of_its_caches() {
        let of = |project, revision| {
            let (project, revision) =
                (ProjectId::parse(project).unwrap(), RevisionId::parse(revision).unwrap());
            KeptObject::each_of(&project, &revision).map(|own| own.folder().unwrap_or(own.key().to_string()))
        };
        let own = ["images/prj_1/rev_1.tar.gz", "image-cache/prj_1/rev_1/", "isr/prj_1/rev_1/"];
        assert_eq!(of("prj_1", "rev_1"), own);
        for other in [of("prj_1", "rev_10"), of("prj_10", "rev_1")].concat() {
            assert!(!own.iter().any(|own| other.starts_with(own)), "{other}");
        }
    }

    #[test]
    fn seals_nothing_as_anything_else() {
        let holds = |digest: &str, bytes| Contents::new(digest, bytes).unwrap();
        let mut sealed: Vec<Vec<u8>> = Vec::new();
        for (object, _) in each() {
            sealed.push(object.sealed(&holds(DIGEST, 1)));
            sealed.push(object.sealed(&holds(DIGEST, 11)));
            sealed.push(object.sealed(&holds(&"0".repeat(64), 1)));
        }
        assert!(sealed.iter().all(|message| message.starts_with(b"weft kept object v1\n")));
        let all = sealed.len();
        sealed.sort();
        sealed.dedup();
        assert_eq!(sealed.len(), all);
    }

    #[test]
    fn a_digest_is_64_lowercase_hexadecimal_digits() {
        assert!(Contents::new(DIGEST, 0).is_some());
        for bad in ["", &DIGEST[1..], &DIGEST.to_uppercase(), &format!("{}\n", &DIGEST[1..])] {
            assert_eq!(Contents::new(bad, 0), None, "{bad}");
        }
    }
}
