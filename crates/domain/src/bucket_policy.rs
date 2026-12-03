//! The least-privilege policy for a team's own bucket (PRD, "Bring your own S3"; decision 0046): the key Weft is
//! given may write, read, delete and list objects under its prefix, and nothing else in the bucket or the account.
//! As an AWS IAM policy (AWS S3 and MinIO take it as it is), and in the words of the providers that scope keys
//! their own way.

use crate::bucket::{BucketError, DEFAULT_PREFIX, valid_bucket, valid_prefix};

/// What a key for `bucket` needs, under `prefix` (`weft` when `None`; empty for the bucket's root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BucketPolicy {
    pub bucket: String,
    pub prefix: String,
    /// The IAM policy, as JSON, two spaces to a level.
    pub iam: String,
    /// How to make the same key on providers that do not take an IAM policy.
    pub elsewhere: Vec<String>,
}

impl BucketPolicy {
    pub fn for_bucket(bucket: &str, prefix: Option<&str>) -> Result<Self, BucketError> {
        let bucket = bucket.trim().to_owned();
        if !valid_bucket(&bucket) {
            return Err(BucketError::Bucket(bucket));
        }
        let prefix = prefix.unwrap_or(DEFAULT_PREFIX).trim().trim_matches('/').to_owned();
        if !valid_prefix(&prefix) {
            return Err(BucketError::Prefix(prefix));
        }
        // Both are held to characters JSON never escapes, so they go into the text as they are.
        let (objects, listing) = if prefix.is_empty() {
            (format!("arn:aws:s3:::{bucket}/*"), String::new())
        } else {
            let only = format!(
                ",\n      \"Condition\": {{ \"StringLike\": {{ \"s3:prefix\": [\"{prefix}/*\"] }} }}"
            );
            (format!("arn:aws:s3:::{bucket}/{prefix}/*"), only)
        };
        let iam = format!(
            r#"{{
  "Version": "2012-10-17",
  "Statement": [
    {{
      "Sid": "WeftObjects",
      "Effect": "Allow",
      "Action": ["s3:PutObject", "s3:GetObject", "s3:DeleteObject"],
      "Resource": "{objects}"
    }},
    {{
      "Sid": "WeftListing",
      "Effect": "Allow",
      "Action": "s3:ListBucket",
      "Resource": "arn:aws:s3:::{bucket}"{listing}
    }}
  ]
}}"#
        );
        let under =
            if prefix.is_empty() { String::new() } else { format!(", with the file name prefix {prefix}/") };
        let elsewhere = vec![
            format!("Cloudflare R2: an API token with Object Read & Write, for {bucket} only."),
            format!("DigitalOcean Spaces: a limited access key with Read/Write/Delete on {bucket} only."),
            format!(
                "Backblaze B2: an application key for {bucket}{under}, that may list, read, write and delete files."
            ),
        ];
        Ok(Self { bucket, prefix, iam, elsewhere })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(policy: &BucketPolicy) -> serde_json::Value {
        serde_json::from_str(&policy.iam).unwrap()
    }

    #[test]
    fn reaches_only_objects_under_the_prefix_and_lists_only_there() {
        let policy = BucketPolicy::for_bucket("acme-weft", None).unwrap();
        assert_eq!(policy.prefix, "weft");
        let value = json(&policy);
        let statements = value["Statement"].as_array().unwrap();
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[0]["Resource"], "arn:aws:s3:::acme-weft/weft/*");
        assert_eq!(
            statements[0]["Action"],
            serde_json::json!(["s3:PutObject", "s3:GetObject", "s3:DeleteObject"])
        );
        assert_eq!(statements[1]["Action"], "s3:ListBucket");
        assert_eq!(statements[1]["Resource"], "arn:aws:s3:::acme-weft");
        assert_eq!(statements[1]["Condition"]["StringLike"]["s3:prefix"], serde_json::json!(["weft/*"]));
        assert!(
            !policy.iam.contains("s3:*") && !policy.iam.contains("\"*\""),
            "nothing wider: {}",
            policy.iam
        );
        assert!(policy.elsewhere.iter().any(|line| line.contains("prefix weft/")));
    }

    #[test]
    fn the_bucket_root_reaches_every_object_in_that_bucket_alone() {
        let policy = BucketPolicy::for_bucket("acme-weft", Some("")).unwrap();
        let value = json(&policy);
        assert_eq!(value["Statement"][0]["Resource"], "arn:aws:s3:::acme-weft/*");
        assert!(value["Statement"][1].get("Condition").is_none());
        let policy = BucketPolicy::for_bucket("acme-weft", Some("/apps/weft/")).unwrap();
        assert_eq!(json(&policy)["Statement"][0]["Resource"], "arn:aws:s3:::acme-weft/apps/weft/*");
    }

    #[test]
    fn a_name_that_would_break_out_of_the_policy_is_refused() {
        for bucket in ["acme\"weft", "acme-weft\"},{\"Effect", "Acme", "*"] {
            assert!(
                matches!(BucketPolicy::for_bucket(bucket, None), Err(BucketError::Bucket(_))),
                "{bucket}"
            );
        }
        for prefix in ["weft\"", "weft/*", "../x", "a b"] {
            assert!(
                matches!(BucketPolicy::for_bucket("acme-weft", Some(prefix)), Err(BucketError::Prefix(_))),
                "{prefix}"
            );
        }
    }
}
