//! Whose word the client takes for Stripe's certificate (decision 2228): Mozilla's authorities', and where those refuse it,
//! those in the file the operator named.

use std::path::PathBuf;

use weft_testkit::own_authority::OwnAuthority;

use super::api::{Api, Call};
use super::tests::{KEY, PLAN, Shared, run, serve};
use super::*;

/// The plan's price read at `url`, and then a customer made, by a client that goes by the authorities in `file`.
fn asked(url: &str, file: Option<PathBuf>) -> Result<(), BillingError> {
    let api = Api::at(url, KEY, PLAN, &Trust::new(file));
    api.call(Call::Get(&[]), &format!("/v1/prices/{PLAN}"), "price")?;
    let form = [("name", "Acme")];
    api.call(Call::PostIdempotent { form: &form, key: "once" }, "/v1/customers", "customer").map(drop)
}

#[test]
fn bills_by_the_authority_the_operator_named_and_each_change_arrives_once() {
    run(async {
        let stripe = OwnAuthority::before(&serve(Shared::default()).await);
        let (url, file) = (stripe.url.clone(), stripe.file());
        blocking(move || asked(&url, Some(file))).await.expect("the price, and a customer");
        assert_eq!(stripe.reached(), [format!("GET /v1/prices/{PLAN}"), "POST /v1/customers".to_owned()]);
    });
}

#[test]
fn is_refused_without_that_authority_and_stripe_hears_nothing() {
    let (stripe, another) = (OwnAuthority::start(|_| (200, "{}")), OwnAuthority::start(|_| (200, "{}")));
    let missing = another.file().with_file_name("missing.pem");
    for file in [None, Some(another.file()), Some(missing)] {
        let names = file.as_ref().map(|file| file.display().to_string()).unwrap_or_default();
        let api = Api::at(&stripe.url, KEY, PLAN, &Trust::new(file));
        // A change is refused as a question is: neither may be sent to whoever is there.
        for call in [Call::Get(&[]), Call::Post(&[("name", "Acme")])] {
            let Err(BillingError::Unreachable(why)) = api.call(call, "/v1/customers", "customer") else {
                panic!("answered by a certificate nobody vouched for, with the file {names:?}")
            };
            assert!(why.contains("UnknownIssuer") && why.contains(&names) && !why.contains(KEY), "{why}");
        }
    }
    assert_eq!(stripe.reached(), [""; 0]);
}
