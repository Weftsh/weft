//! `weft storage` (decision 0046): the team's own bucket.

use std::io::BufRead;

use weft_contracts::{ApiError, BucketUnanswered, ConnectStorage, StoragePolicy, StorageStatus};

use crate::Done;
use crate::args::StorageCommand;
use crate::client::Client;

/// Which command answered, for what it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Said {
    Connected,
    Shown,
    Disconnected,
}

pub(crate) fn execute(
    client: &Client,
    command: StorageCommand,
    env: &impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
) -> Result<Done, ApiError> {
    match command {
        StorageCommand::Connect { endpoint, region, bucket, prefix, access_key_id } => {
            let secret_access_key =
                crate::secret::read(env, "AWS_SECRET_ACCESS_KEY", input, "secret access key")?;
            let request =
                ConnectStorage { endpoint, region, bucket, prefix, access_key_id, secret_access_key };
            client.put("/v1/storage", &request).map(|status| Done::Storage(Said::Connected, status))
        }
        StorageCommand::Show => client.get("/v1/storage").map(|status| Done::Storage(Said::Shown, status)),
        StorageCommand::Disconnect => {
            client.delete("/v1/storage").map(|status| Done::Storage(Said::Disconnected, status))
        }
        StorageCommand::Policy { bucket, prefix } => {
            let prefix = prefix.map(|p| format!("&prefix={}", crate::segment(&p))).unwrap_or_default();
            let path = format!("/v1/storage/policy?bucket={}{prefix}", crate::segment(&bucket));
            client.get(&path).map(Done::StoragePolicy)
        }
    }
}

/// The policy, ready to paste, then how to make the same key where IAM policies are not taken.
pub(crate) fn policy_text(policy: &StoragePolicy) -> String {
    let place = if policy.prefix.is_empty() {
        format!("{} (the whole bucket)", policy.bucket)
    } else {
        format!("{}/{}/", policy.bucket, policy.prefix)
    };
    let elsewhere: String = policy.elsewhere.iter().map(|line| format!("\n  {line}")).collect();
    format!(
        "The key Weft is given needs to write, read, delete and list in {place}, and nothing else. On AWS S3 or \
         MinIO, attach this policy to it:\n\n{}\n\nElsewhere:{elsewhere}",
        policy.iam
    )
}

pub(crate) fn text(said: Said, status: &StorageStatus) -> String {
    match (said, &status.bucket) {
        (Said::Disconnected, _) => {
            "Disconnected the bucket: servers keep new builds on their own disk. What is in it stays there."
                .to_owned()
        }
        (_, None) => {
            "No bucket is connected: each server keeps its builds on its own disk, so an app moves to another \
             server by building again. Connect one with `weft storage connect`."
                .to_owned()
        }
        (said, Some(bucket)) => {
            let place = if bucket.prefix.is_empty() {
                format!("{} (the whole bucket)", bucket.bucket)
            } else {
                format!("{}/{}/", bucket.bucket, bucket.prefix)
            };
            let first = match said {
                Said::Connected => {
                    format!(
                        "Connected {place}: writing, reading and deleting all worked. Servers keep each build \
                         they make there from now on."
                    )
                }
                _ => format!("Servers keep their builds in {place}."),
            };
            format!(
                "{first}\n  endpoint     {}\n  region       {}\n  access key   {}{}",
                bucket.endpoint,
                bucket.region,
                bucket.access_key_id,
                degraded(&status.degraded)
            )
        }
    }
}

/// The servers the bucket has stopped answering (decision 0169), if any: what that means, then one line each.
fn degraded(servers: &[BucketUnanswered]) -> String {
    if servers.is_empty() {
        return String::new();
    }
    let lines: String = servers
        .iter()
        .map(|s| format!("\n  {}  {}  {}", s.server, crate::agents::ago(s.for_seconds), s.why))
        .collect();
    let count = match servers.len() {
        1 => "one of the team's servers".to_owned(),
        n => format!("{n} of the team's servers"),
    };
    format!(
        "\nDegraded: the bucket stopped answering {count}. Builds made there wait on its disk and are sent once \
         it answers.{lines}"
    )
}
