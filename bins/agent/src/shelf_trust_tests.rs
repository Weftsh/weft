//! Whose word an agent takes for its team's bucket's certificate (decision 2226): Mozilla's authorities', and where those
//! refuse it, those in the file its operator named.

use std::path::PathBuf;

use weft_domain::BucketArea;
use weft_testkit::own_authority::OwnAuthority;
use weft_testkit::{TempDir, traced};

use super::*;
use crate::claimed::tests::config;

/// A bucket that takes everything, and holds one object; and a control plane with nothing to say.
fn answer(call: &str) -> (u16, &'static str) {
    match call {
        call if call.contains("list-type=2") => (
            200,
            "<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><Name>weft</Name><Prefix></Prefix><KeyCount>1</KeyCount><MaxKeys>1000</MaxKeys>\
             <IsTruncated>false</IsTruncated><Contents><Key>blobs/x</Key><LastModified>2026-12-04T10:15:00.000Z\
             </LastModified><Size>4</Size></Contents></ListBucketResult>",
        ),
        call if call.starts_with("GET /weft/") => (200, "kept"),
        _ => (200, "{}"),
    }
}

fn agent(data: &TempDir, control_plane: &str, cert_file: Option<PathBuf>) -> Agent {
    let config = crate::Config { cert_file, ..config(data, control_plane) };
    let source = weft_adapter_fakes::FixtureSource::new("acme/shop", &[]);
    let runner = weft_adapter_fakes::ScriptedRunner::default();
    let runtime = weft_adapter_fakes::MemoryRuntime::default();
    Agent::new(config, Box::new(source), Box::new(runner), Box::new(runtime)).unwrap()
}

/// The bucket at `endpoint`, as `agent` opens it for a job.
fn opened(agent: &Agent, endpoint: &str) -> Arc<dyn Shelf> {
    let bucket = AgentBucket {
        endpoint: endpoint.to_owned(),
        region: "us-east-1".to_owned(),
        bucket: "weft".to_owned(),
        prefix: String::new(),
        access_key_id: "AKIAWEFTTEST".to_owned(),
        secret_access_key: "the-secret-key".to_owned(),
    };
    (agent.buckets)(&bucket).unwrap()
}

/// What each kind of call to `shelf` came to.
fn used(shelf: &dyn Shelf, dir: &TempDir) -> [Result<(), String>; 6] {
    let key = ObjectKey::new(BucketArea::Blobs, "x").unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, "kept").unwrap();
    let is = |holds: bool| if holds { Ok(()) } else { Err("another answer".to_owned()) };
    [
        shelf.put(&key, b"kept".to_vec()),
        shelf.put_file(&key, &file),
        shelf.get(&key, 4).and_then(|held| is(held == Held::Whole(b"kept".to_vec()))),
        shelf.get_file(&key, &file, 4).and_then(|held| is(held == Held::Whole(()))),
        shelf.list("").and_then(|keys| is(keys == [key.clone()])),
        shelf.delete(&key),
    ]
}

/// #2226: such an agent came online, and then failed at the bucket.
#[test]
fn an_agent_uses_a_bucket_behind_a_certificate_that_only_its_named_roots_hold() {
    let data = TempDir::new("shelf-own-authority");
    let bucket = OwnAuthority::start(answer);
    let agent = agent(&data, "http://127.0.0.1:9", Some(bucket.file()));
    for came_to in used(&*opened(&agent, &bucket.url), &data) {
        assert_eq!(came_to, Ok(()));
    }
    let reached = bucket.reached();
    let methods: Vec<_> = reached.iter().map(|call| call.split(' ').next().unwrap()).collect();
    assert_eq!(methods, ["PUT", "PUT", "GET", "GET", "GET", "DELETE"]);
}

#[test]
fn no_call_reaches_a_bucket_whose_certificate_nobody_named_holds_and_no_signed_url_is_told() {
    let data = TempDir::new("shelf-refused");
    let (bucket, another) = (OwnAuthority::start(answer), OwnAuthority::start(answer));
    let missing = data.path().join("missing.pem");
    let elsewhere = bucket.url.replace("127.0.0.1", "localhost");
    for (endpoint, file, says) in [
        (&bucket.url, None, String::new()),
        (&bucket.url, Some(another.file()), another.file().display().to_string()),
        (&bucket.url, Some(missing.clone()), missing.display().to_string()),
        (&elsewhere, Some(bucket.file()), "not valid for name".to_owned()),
    ] {
        let agent = agent(&data, "http://127.0.0.1:9", file);
        let (came_to, events) = traced(|| used(&*opened(&agent, endpoint), &data));
        for came_to in came_to {
            let why = came_to.unwrap_err();
            assert!(why.contains("UnknownIssuer") && why.contains(&says), "{why}");
            assert!(!why.contains("X-Amz"), "{why}");
        }
        assert!(!format!("{events:?}").contains("X-Amz"), "{events:?}");
    }
    assert_eq!(bucket.reached(), [""; 0]);
}

#[test]
fn a_missing_file_stops_no_call_to_a_bucket_that_does_not_need_it() {
    let data = TempDir::new("shelf-unneeded");
    let agent = agent(&data, "http://127.0.0.1:9", Some(data.path().join("missing.pem")));
    let bucket = weft_testkit::closing::Closing::after(1, "kept");
    let key = ObjectKey::new(BucketArea::Blobs, "x").unwrap();
    assert_eq!(opened(&agent, &bucket.url).get(&key, 4), Ok(Held::Whole(b"kept".to_vec())));
}

/// Whoever runs the named authority can read these calls, and the file may have been named for the control plane alone.
#[test]
fn warns_of_the_bucket_once_after_it_warned_of_the_control_plane() {
    let data = TempDir::new("shelf-said");
    let both = OwnAuthority::start(answer);
    let agent = agent(&data, &both.url, Some(both.file()));
    let warned = |calls: &dyn Fn()| {
        let ((), events) = traced(calls);
        let warned = events.into_iter().filter(|event| event.message().contains("SSL_CERT_FILE"));
        warned.collect::<Vec<_>>()
    };
    let asked = warned(&|| drop(agent.client.claim(Vec::new(), None, None, Vec::new())));
    let [asked] = asked.as_slice() else { panic!("one warning: {asked:?}") };
    assert!(asked.message().contains("calls to the control plane"), "{asked:?}");

    // Each job opens the bucket anew, and a folder is fetched beside the store.
    let jobs = warned(&|| {
        for _ in 0..2 {
            used(&*opened(&agent, &both.url), &data).into_iter().for_each(|came_to| came_to.unwrap());
        }
        let fetched = crate::folder::from_bucket(agent.client.bucket_trust(), &both.url, 2);
        assert_eq!(fetched, Ok(b"{}".to_vec()));
    });
    let [warning] = jobs.as_slice() else { panic!("one warning: {jobs:?}") };
    assert_eq!(warning.level, "WARN");
    assert_eq!(warning.fields.get("file"), Some(&both.file().display().to_string()));
    assert!(warning.message().contains("calls to the team's bucket"), "{warning:?}");
    assert!(warning.message().contains("whoever runs that authority can read these calls"), "{warning:?}");
}
