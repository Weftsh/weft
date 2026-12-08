//! The contracts against a real bucket, on demand (`.github/workflows/vendors.yml`, decision 0125): AWS S3,
//! DigitalOcean Spaces, Cloudflare R2, Backblaze B2 or MinIO, answering for what the stand-in in `stand_in.rs`
//! answers for here.
//!
//! ```sh
//! WEFT_BUCKET_ENDPOINT=https://s3.eu-central-1.amazonaws.com WEFT_BUCKET_REGION=eu-central-1 \
//!   WEFT_BUCKET_NAME=... WEFT_BUCKET_KEY=... WEFT_BUCKET_SECRET=... WEFT_BUCKET_PREFIX=weft-contract/<run> \
//!   cargo nextest run -p weft-adapter-s3 --features bucket bucket
//! ```
//!
//! The key holds Weft's own least-privilege policy (`weft storage policy`) for the bucket and a prefix the run's
//! is under, nothing more: the contract is what Weft does with the key a team gives it. Each case works under a
//! prefix of its own, made from the system's randomness, under `WEFT_BUCKET_PREFIX`, so cases run side by side and
//! a run starts from nothing whatever the last one left; the job removes the run's prefix when it ends.

use std::io::Read;

use weft_testkit::blob_store::{Answer, Asked};

use super::{S3Location, S3Store};

/// A setting the run needs, which the job names.
fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name}: see this module's doc comment"))
}

/// A prefix no other case and no other run has.
fn own_prefix() -> String {
    let mut bytes = [0u8; 8];
    std::fs::File::open("/dev/urandom").and_then(|mut random| random.read_exact(&mut bytes)).unwrap();
    let case: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}/{case}", setting("WEFT_BUCKET_PREFIX").trim_end_matches('/'))
}

fn store() -> S3Store {
    let location = S3Location {
        endpoint: setting("WEFT_BUCKET_ENDPOINT"),
        region: setting("WEFT_BUCKET_REGION"),
        bucket: setting("WEFT_BUCKET_NAME"),
    };
    S3Store::new(&location, &setting("WEFT_BUCKET_KEY"), &setting("WEFT_BUCKET_SECRET"), &own_prefix())
        .unwrap()
}

async fn fresh() -> (S3Store, ()) {
    (store(), ())
}

/// A request to a signed URL, as a client sends it: with no credentials of its own, the URL is all it has.
fn fetch(asked: Asked) -> Answer {
    Box::pin(async move {
        tokio::task::spawn_blocking(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
            let answer = match asked.method {
                "PUT" => agent.put(&asked.url).send(&asked.body[..]),
                _ => agent.get(&asked.url).call(),
            };
            let mut answer = answer.unwrap();
            (answer.status().as_u16(), answer.body_mut().read_to_vec().unwrap())
        })
        .await
        .unwrap()
    })
}

async fn signing() -> (S3Store, fn(Asked) -> Answer) {
    (store(), fetch)
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

weft_testkit::object_store_contract!(async fresh(), run);
weft_testkit::blob_store_contract!(async signing(), run);
