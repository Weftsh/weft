//! A team's own bucket (PRD, "Bring your own S3"; decision 0046): where it is, the access key that reads and
//! writes it and its secret, sealed. A team connects one; without one, every server keeps its objects on disk.

use std::fmt;

use crate::{TeamId, Timestamp};

/// Where a bucket is and the prefix Weft keeps its objects under, each checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BucketPlace {
    /// `https://host` or `http://host:port`, lowercase, with no path.
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    /// Empty, or segments separated by `/` with none at either end.
    pub prefix: String,
}

/// A team's connected bucket.
#[derive(Clone, PartialEq, Eq)]
pub struct StorageConnection {
    pub team: TeamId,
    pub place: BucketPlace,
    /// The access key's id, which is not a secret: S3 sends it in every request.
    pub access_key: String,
    pub sealed_secret: Vec<u8>,
    pub connected_at: Timestamp,
}

impl fmt::Debug for StorageConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StorageConnection")
            .field("team", &self.team)
            .field("place", &self.place)
            .finish_non_exhaustive()
    }
}

/// The prefix a bucket gets when none is given.
pub const DEFAULT_PREFIX: &str = "weft";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BucketError {
    #[error(
        "`{0}` is not an S3 endpoint: give its address with https:// and no path, such as https://s3.eu-central-1.amazonaws.com"
    )]
    Endpoint(String),
    #[error("`{0}` is not a region: letters, digits and hyphens, such as eu-central-1, fra1 or auto")]
    Region(String),
    #[error(
        "`{0}` is not a bucket name: 3 to 63 lowercase letters, digits, dots and hyphens, starting and ending with a letter or digit"
    )]
    Bucket(String),
    #[error("`{0}` is not a prefix: letters, digits, `.`, `_` and `-`, in segments separated by `/`")]
    Prefix(String),
    #[error("the access key id is missing or has spaces in it")]
    AccessKey,
    #[error("the secret access key is missing")]
    Secret,
}

impl BucketPlace {
    /// A place from what a person typed: the endpoint is lowercased and loses a trailing `/`, the prefix its
    /// leading and trailing `/` (an empty one keeps objects at the bucket's root; `None` is `weft`).
    pub fn parse(
        endpoint: &str,
        region: &str,
        bucket: &str,
        prefix: Option<&str>,
    ) -> Result<Self, BucketError> {
        let endpoint = endpoint.trim().trim_end_matches('/').to_ascii_lowercase();
        if !valid_endpoint(&endpoint) {
            return Err(BucketError::Endpoint(endpoint));
        }
        let region = region.trim().to_ascii_lowercase();
        if region.is_empty()
            || region.len() > 40
            || !region.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(BucketError::Region(region));
        }
        let bucket = bucket.trim().to_owned();
        if !valid_bucket(&bucket) {
            return Err(BucketError::Bucket(bucket));
        }
        let prefix = prefix.unwrap_or(DEFAULT_PREFIX).trim().trim_matches('/').to_owned();
        if !valid_prefix(&prefix) {
            return Err(BucketError::Prefix(prefix));
        }
        Ok(Self { endpoint, region, bucket, prefix })
    }
}

/// Checks an access key's id and secret as typed; both are kept as given, trimmed.
pub fn check_bucket_keys(access_key: &str, secret: &str) -> Result<(), BucketError> {
    let key = access_key.trim();
    if key.is_empty() || key.len() > 128 || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err(BucketError::AccessKey);
    }
    if secret.trim().is_empty() || secret.len() > 1024 {
        return Err(BucketError::Secret);
    }
    Ok(())
}

fn valid_endpoint(endpoint: &str) -> bool {
    let Some(rest) = endpoint.strip_prefix("https://").or_else(|| endpoint.strip_prefix("http://")) else {
        return false;
    };
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    let port_ok = port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()));
    let labels_ok = host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    });
    port_ok && !host.is_empty() && host.len() <= 253 && labels_ok
}

pub(crate) fn valid_bucket(bucket: &str) -> bool {
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    (3..=63).contains(&bucket.len())
        && edge(bucket.chars().next())
        && edge(bucket.chars().last())
        && !bucket.contains("..")
        && bucket.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

pub(crate) fn valid_prefix(prefix: &str) -> bool {
    prefix.is_empty()
        || (prefix.len() <= 200
            && prefix.split('/').all(|segment| {
                !segment.is_empty()
                    && !segment.starts_with('.')
                    && segment.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(endpoint: &str, bucket: &str, prefix: Option<&str>) -> Result<BucketPlace, BucketError> {
        BucketPlace::parse(endpoint, "eu-central-1", bucket, prefix)
    }

    #[test]
    fn reads_the_five_providers_endpoints() {
        for endpoint in [
            "https://s3.eu-central-1.amazonaws.com",
            "https://fra1.digitaloceanspaces.com/",
            "https://0123abcd.r2.cloudflarestorage.com",
            "https://s3.us-west-004.backblazeb2.com",
            "http://minio.internal:9000",
            "HTTPS://S3.AMAZONAWS.COM",
        ] {
            let place = place(endpoint, "acme-weft", None).unwrap();
            assert!(!place.endpoint.ends_with('/') && place.endpoint == place.endpoint.to_lowercase());
            assert_eq!(place.prefix, "weft");
        }
    }

    #[test]
    fn refuses_an_endpoint_with_a_path_a_login_or_no_scheme() {
        for endpoint in [
            "s3.amazonaws.com",
            "ftp://s3.amazonaws.com",
            "https://s3.amazonaws.com/acme-weft",
            "https://user:pw@s3.amazonaws.com",
            "https://s3.amazonaws.com?x=1",
            "https://",
            "https://s3..amazonaws.com",
            "https://host:99999999",
            "https://host:",
        ] {
            assert!(
                matches!(place(endpoint, "acme-weft", None), Err(BucketError::Endpoint(_))),
                "{endpoint}"
            );
        }
    }

    #[test]
    fn holds_bucket_names_to_s3s_rules() {
        for good in ["abc", "acme-weft", "acme.weft.2026"] {
            assert!(place("https://s3.amazonaws.com", good, None).is_ok(), "{good}");
        }
        for bad in ["ab", "Acme", "-acme", "acme-", "acme..weft", "acme_weft", &"a".repeat(64)] {
            assert!(place("https://s3.amazonaws.com", bad, None).is_err(), "{bad}");
        }
    }

    #[test]
    fn trims_a_prefix_and_refuses_one_that_climbs_out() {
        assert_eq!(
            place("https://s3.amazonaws.com", "abc", Some("/apps/weft/")).unwrap().prefix,
            "apps/weft"
        );
        assert_eq!(place("https://s3.amazonaws.com", "abc", Some("")).unwrap().prefix, "");
        for bad in ["a//b", "../x", "a/.hidden", "a b", "a\\b"] {
            assert!(matches!(
                place("https://s3.amazonaws.com", "abc", Some(bad)),
                Err(BucketError::Prefix(_))
            ));
        }
    }

    #[test]
    fn refuses_empty_keys_and_never_shows_a_secret() {
        assert_eq!(check_bucket_keys("", "s"), Err(BucketError::AccessKey));
        assert_eq!(check_bucket_keys("AKIA X", "s"), Err(BucketError::AccessKey));
        assert_eq!(check_bucket_keys("AKIA", "  "), Err(BucketError::Secret));
        assert_eq!(check_bucket_keys("AKIA", "s3cr3t"), Ok(()));
        let connection = StorageConnection {
            team: TeamId::first(),
            place: place("https://s3.amazonaws.com", "abc", None).unwrap(),
            access_key: "AKIA".to_owned(),
            sealed_secret: b"sealed-bytes".to_vec(),
            connected_at: Timestamp::from_millis(1),
        };
        assert!(!format!("{connection:?}").contains("sealed"));
    }
}
