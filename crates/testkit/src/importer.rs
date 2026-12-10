//! The `Importer` contract: `weft_testkit::importer_contract!(async make(), run)`, where `make` gives
//! `(importer, guard)` for a host on which the token `vercel-token` can see the project `storefront`
//! (`prj_abc` by the host's own id): linked to `acme/storefront`, in `apps/web`, with `DATABASE_URL` (production),
//! `API_URL` (preview and development), `STRIPE_KEY` kept sensitive (production and preview), and the domains
//! `storefront.com` and `storefront.vercel.app`.

use weft_ports::{ImportError, Importer};

pub async fn reads_a_project_its_token_can_see(importer: &impl Importer) {
    let project = importer.read("vercel-token", None, "storefront").await.unwrap();
    assert_eq!(project.id, "prj_abc");
    assert_eq!(project.name, "storefront");
    assert_eq!(project.repo.as_deref(), Some("acme/storefront"));
    assert_eq!(project.root_directory.as_deref(), Some("apps/web"));
    let database = project.variables.iter().find(|v| v.name == "DATABASE_URL").expect("DATABASE_URL");
    assert_eq!(database.value.as_deref(), Some("postgres://db.internal/shop"));
    assert_eq!(database.targets, ["production"]);
    let api = project.variables.iter().find(|v| v.name == "API_URL").expect("API_URL");
    assert_eq!(api.targets, ["preview", "development"]);
    let mut domains = project.domains.clone();
    domains.sort();
    assert_eq!(domains, ["storefront.com", "storefront.vercel.app"]);
}

pub async fn says_when_a_value_is_kept_from_it(importer: &impl Importer) {
    let project = importer.read("vercel-token", None, "storefront").await.unwrap();
    let stripe = project.variables.iter().find(|v| v.name == "STRIPE_KEY").expect("STRIPE_KEY");
    assert_eq!(stripe.value, None);
}

pub async fn refuses_a_wrong_token(importer: &impl Importer) {
    let refused = importer.read("not-the-token", None, "storefront").await;
    assert!(matches!(refused, Err(ImportError::Refused(_))), "{refused:?}");
}

pub async fn says_when_the_project_is_not_there(importer: &impl Importer) {
    let missing = importer.read("vercel-token", None, "no-such-project").await;
    assert_eq!(missing, Err(ImportError::NotFound("no-such-project".to_owned())));
}

#[macro_export]
macro_rules! importer_contract {
    (async $make:expr, $run:path) => {
        mod importer_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(importer; async $make, $run;
                reads_a_project_its_token_can_see,
                says_when_a_value_is_kept_from_it,
                refuses_a_wrong_token,
                says_when_the_project_is_not_there);
        }
    };
}
