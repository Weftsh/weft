//! Whose word the client takes for Route 53's certificate (decision 2228): Mozilla's authorities', and where those refuse
//! it, those in the file the operator named.

use std::path::PathBuf;

use weft_ports::Dns;
use weft_testkit::own_authority::OwnAuthority;

use super::*;
use crate::stand_in::{KEY_ID, key, make, run, serve};

const SHOP: &str = "shop.weft.test";

/// `SHOP` published through the API at `url`, by a client that goes by the authorities in `file`.
async fn published(url: &str, file: Option<PathBuf>) -> Result<(), DnsError> {
    let dns = Route53::at(url, key(KEY_ID), &["weft.test"], &Trust::new(file));
    dns.publish(SHOP, &BTreeSet::from([IpAddr::from([203, 0, 113, 7])])).await
}

#[test]
fn publishes_by_the_authority_the_operator_named_and_each_change_arrives_once() {
    run(async {
        let (dns, account) = make().await;
        let route53 = OwnAuthority::before(&serve(Arc::clone(&account)).await);
        published(&route53.url, Some(route53.file())).await.expect("the name published");
        assert_eq!(dns.published().await.unwrap().len(), 1);
        let reached = route53.reached();
        let changes: Vec<_> = reached.iter().filter(|call| !call.starts_with("GET ")).collect();
        assert_eq!(
            changes,
            ["POST /2013-04-01/hostedzone/ZWEFT/rrset/"],
            "each change arrived once: {reached:?}"
        );
        assert_eq!(account.lock().unwrap().batches, 1);
    });
}

#[test]
fn is_refused_without_that_authority_and_route53_hears_nothing() {
    run(async {
        let route53 = OwnAuthority::before(&serve(make().await.1).await);
        let another = OwnAuthority::start(|_| (200, "{}"));
        let missing = another.file().with_file_name("missing.pem");
        for file in [None, Some(another.file()), Some(missing)] {
            let names = file.as_ref().map(|file| file.display().to_string()).unwrap_or_default();
            let Err(DnsError::Unavailable(why)) = published(&route53.url, file).await else {
                panic!("published by a certificate nobody vouched for, with the file {names:?}")
            };
            assert!(why.contains("UnknownIssuer") && why.contains(&names), "{why}");
        }
        assert_eq!(route53.reached(), [""; 0]);
    });
}
