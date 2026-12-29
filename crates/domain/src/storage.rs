//! Where things live in a customer's bucket (or on local disk when no bucket is connected).
//!
//! One bucket, one prefix per kind of object, so credentials can be scoped per prefix and a lifecycle rule
//! can expire build caches without touching snapshots.

use std::fmt;

/// The kinds of object Weft keeps, each under its own prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BucketArea {
    /// Immutable, hash-keyed static assets.
    Assets,
    /// Dependency and layer caches for builds.
    Cache,
    /// OCI images, one per revision, so rollback never rebuilds.
    Images,
    /// Files apps store through the blob API.
    Blobs,
    /// Resized images.
    ImageCache,
    /// Revalidated page caches.
    Isr,
    /// Checkpoints of frozen apps.
    Snapshots,
    /// Folders uploaded to deploy, each until its build is over (decision 0096).
    Uploads,
    /// Dumps of the team's marketplace services (decision 0214): never removed by Weft.
    Marketplace,
}

impl BucketArea {
    pub const ALL: [Self; 9] = [
        Self::Assets,
        Self::Cache,
        Self::Images,
        Self::Blobs,
        Self::ImageCache,
        Self::Isr,
        Self::Snapshots,
        Self::Uploads,
        Self::Marketplace,
    ];

    /// The prefix, with its trailing slash.
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Assets => "assets/",
            Self::Cache => "cache/",
            Self::Images => "images/",
            Self::Blobs => "blobs/",
            Self::ImageCache => "image-cache/",
            Self::Isr => "isr/",
            Self::Snapshots => "snapshots/",
            Self::Uploads => "uploads/",
            Self::Marketplace => "marketplace/",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("an object key needs at least one segment after its area")]
    Empty,
    #[error("object keys are at most {MAX_KEY_LEN} bytes")]
    TooLong,
    #[error(
        "`{0}` is not a valid key segment: use letters, digits, `.`, `_`, `-` and `=`, not starting with `.`"
    )]
    BadSegment(String),
}

pub const MAX_KEY_LEN: usize = 1024;

/// A key inside one area: `snapshots/proj_1/rev_9.ckpt`. Segments never start with `.` and never contain
/// `/`, `\` or `..`, so a key can be mapped onto a filesystem without escaping its root.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectKey(String);

impl ObjectKey {
    /// A key in `area` from `path`, whose segments are separated by `/`.
    pub fn new(area: BucketArea, path: &str) -> Result<Self, KeyError> {
        Self::parse(&format!("{}{path}", area.prefix()))
    }

    /// A full key, including its area prefix, as read back from a store.
    pub fn parse(key: &str) -> Result<Self, KeyError> {
        if key.len() > MAX_KEY_LEN {
            return Err(KeyError::TooLong);
        }
        let mut segments = key.split('/');
        let area = segments.next().unwrap_or_default();
        if !BucketArea::ALL.iter().any(|a| a.prefix().trim_end_matches('/') == area) {
            return Err(KeyError::BadSegment(area.to_owned()));
        }
        let mut count = 0;
        for segment in segments {
            if !valid_segment(segment) {
                return Err(KeyError::BadSegment(segment.to_owned()));
            }
            count += 1;
        }
        if count == 0 {
            return Err(KeyError::Empty);
        }
        Ok(Self(key.to_owned()))
    }

    /// A key from parts the domain already knows are valid segments, within the limit (a blob's, decision 0058).
    pub(crate) const fn trusted(key: String) -> Self {
        Self(key)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The key's segments, area first.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }
}

impl fmt::Display for ObjectKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub(crate) fn valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.starts_with('.')
        && segment.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '='))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn builds_keys_under_their_area() {
        let key = ObjectKey::new(BucketArea::Snapshots, "proj_1/rev_9.ckpt").unwrap();
        assert_eq!(key.as_str(), "snapshots/proj_1/rev_9.ckpt");
        assert_eq!(ObjectKey::parse(key.as_str()), Ok(key));
    }

    #[test]
    fn refuses_keys_that_could_escape_a_directory() {
        for bad in ["../etc/passwd", "proj/../../x", "proj/.hidden", "a//b", "a\\b", "", "a/"] {
            assert!(ObjectKey::new(BucketArea::Blobs, bad).is_err(), "{bad} was accepted");
        }
        assert_eq!(ObjectKey::parse("elsewhere/x"), Err(KeyError::BadSegment("elsewhere".to_owned())));
        assert_eq!(ObjectKey::parse("blobs"), Err(KeyError::Empty));
    }

    proptest! {
        #[test]
        fn no_accepted_key_has_a_dot_dot_or_hidden_segment(path in "[a-z./_-]{1,40}") {
            if let Ok(key) = ObjectKey::new(BucketArea::Cache, &path) {
                prop_assert!(key.segments().all(|s| !s.is_empty() && !s.starts_with('.')));
            }
        }
    }
}
