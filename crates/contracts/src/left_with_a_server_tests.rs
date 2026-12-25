//! What a server is handed as it works, and what ends each secret of it once the server is removed.

use std::collections::BTreeSet;

/// Whether a field's name reads like a secret's: one of its words is a word for one, or for what holds one.
fn reads_like_a_secret(field: &str) -> bool {
    let words = ["token", "key", "secret", "password", "passphrase", "credential", "script", "env", "url"];
    field.split('_').any(|word| words.contains(&word.trim_end_matches('s')))
}

/// Every secret a server is handed as it works, and what ends the copy it may have kept once it leaves its team
/// (decision 0063). Removing a server stops what it would be handed next, and nothing it was handed before.
const LEFT_WITH_A_SERVER: &[(&str, &str)] = &[
    ("bucket.secret_access_key", "a new key at the bucket's provider: `ServerRemoved.bucket_key` says so"),
    (
        "job.work.env",
        "a new value of each variable at its source, and `weft app-key rotate` (docs/self-hosting.md)",
    ),
    ("job.work.token", "itself, an hour after GitHub gave it, for one repository"),
    ("job.work.upload.url", "itself, an hour after it was signed, for one archive"),
    ("deliveries.key", "`weft app-key rotate`"),
];

/// Read of the answers themselves, each written whole here: a field added to one does not compile until it is, and one
/// that reads like a secret fails until what ends it is said above.
#[test]
fn every_secret_a_server_is_handed_says_what_ends_it_once_the_server_leaves() {
    let some = || Some("said".to_owned());
    let bucket = crate::AgentBucket {
        endpoint: String::new(),
        region: String::new(),
        bucket: String::new(),
        prefix: String::new(),
        access_key_id: String::new(),
        secret_access_key: String::new(),
    };
    let work = crate::Work::Build {
        project: String::new(),
        revision: String::new(),
        repo: String::new(),
        branch: String::new(),
        commit: some(),
        env: [("API_KEY".to_owned(), String::new())].into(),
        root: some(),
        production: true,
        pushed: true,
        token: Some(Box::new(weft_domain::RepoToken::new("ghs_1", weft_domain::Timestamp::from_millis(1)))),
        toolchain: None,
        ahead: true,
        built_ahead: true,
        again: true,
        upload: Some(Box::new(crate::uploads::FolderArchive {
            url: String::new(),
            bytes: 1,
            sha256: String::new(),
        })),
        build: Box::default(),
        worker_only: true,
        urls: None,
        previous: some(),
        github: None,
        related: None,
        memory_mb: None,
    };
    let job = crate::AssignedJob { id: String::new(), work, lease_seconds: 1 };
    let delivery = crate::AssignedDelivery {
        job: String::new(),
        project: String::new(),
        host: String::new(),
        path: String::new(),
        payload: String::new(),
        attempt: 1,
        key: String::new(),
        lease_seconds: 1,
    };
    let answers = [
        serde_json::to_value(crate::AgentStorage { bucket: Some(bucket), keys: vec![String::new()] }),
        serde_json::to_value(crate::Claimed {
            job: Some(job),
            changed: false,
            update: None,
            lines_from: None,
        }),
        serde_json::to_value(crate::Deliveries { deliveries: vec![delivery] }),
    ];
    let mut handed = BTreeSet::new();
    for answer in answers {
        secrets_in("", &answer.unwrap(), &mut handed);
    }
    // Which key is the bucket's, and the control plane's public keys.
    handed.retain(|field| field != "bucket.access_key_id" && field != "keys");
    assert_eq!(handed, LEFT_WITH_A_SERVER.iter().map(|(field, _)| (*field).to_owned()).collect());
}

/// The fields of `answer`, by their path in it, that read like a secret, hold an app's variables or are a signed URL.
fn secrets_in(at: &str, answer: &serde_json::Value, found: &mut BTreeSet<String>) {
    for each in answer.as_array().into_iter().flatten() {
        secrets_in(at, each, found);
    }
    for (name, value) in answer.as_object().into_iter().flatten() {
        let path = if at.is_empty() { name.clone() } else { format!("{at}.{name}") };
        if reads_like_a_secret(name) {
            found.insert(path);
        } else {
            secrets_in(&path, value, found);
        }
    }
}
