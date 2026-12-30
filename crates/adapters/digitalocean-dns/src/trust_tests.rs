//! Whose word the client takes for DigitalOcean's certificate (decision 2228): Mozilla's authorities', and where those refuse
//! it, those in the file the operator named.

use std::path::PathBuf;

use weft_ports::Dns;
use weft_testkit::own_authority::OwnAuthority;

use super::*;
use crate::stand_in::{TOKEN, make, run, serve};

const SHOP: &str = "shop.weft.test";
/// What the API is under, at its own address too.
const PATH: &str = "/v2";

/// `SHOP` published through the API at `url`, by a client that goes by the authorities in `file`.
async fn published(url: &str, file: Option<PathBuf>) -> Result<(), DnsError> {
    let dns = DigitalOcean::at(&format!("{url}{PATH}"), TOKEN, &["weft.test"], &Trust::new(file));
    dns.publish(SHOP, &BTreeSet::from([IpAddr::from([203, 0, 113, 7])])).await
}

#[test]
fn publishes_by_the_authority_the_operator_named_and_each_change_arrives_once() {
    run(async {
        let (dns, account) = make().await;
        let digitalocean = OwnAuthority::before(serve(account).await.trim_end_matches(PATH));
        published(&digitalocean.url, Some(digitalocean.file())).await.expect("the name published");
        assert_eq!(dns.published().await.unwrap().len(), 1);
        // The address, and the mark that says it is Weft's.
        let reached = digitalocean.reached();
        let changes: Vec<_> = reached.iter().filter(|call| !call.starts_with("GET ")).collect();
        assert_eq!(
            changes, ["POST /v2/domains/weft.test/records"; 2],
            "each change arrived once: {reached:?}"
        );
    });
}

#[test]
fn is_refused_without_that_authority_and_digitalocean_hears_nothing() {
    run(async {
        let digitalocean = OwnAuthority::before(serve(make().await.1).await.trim_end_matches(PATH));
        let another = OwnAuthority::start(|_| (200, "{}"));
        let missing = another.file().with_file_name("missing.pem");
        for file in [None, Some(another.file()), Some(missing)] {
            let names = file.as_ref().map(|file| file.display().to_string()).unwrap_or_default();
            let Err(DnsError::Unavailable(why)) = published(&digitalocean.url, file).await else {
                panic!("published by a certificate nobody vouched for, with the file {names:?}")
            };
            assert!(why.contains("UnknownIssuer") && why.contains(&names), "{why}");
        }
        assert_eq!(digitalocean.reached(), [""; 0]);
    });
}
