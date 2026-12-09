use std::collections::BTreeMap;

use weft_domain::{Conditions, ConfigKind, DeploySpec, Rewrite};

use weft_testkit::TempDir;

use super::*;

fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

#[test]
fn keeps_only_what_the_routes_list_readable_by_this_user_alone() {
    let data = TempDir::new("route-vars");
    std::fs::create_dir_all(data.path().join("builds/prj_1")).unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Vercel);
    spec.rewrites = vec![Rewrite {
        source: "/docs/:p*".into(),
        destination: "$DOCS/$VERCEL_ENV/:p*".into(),
        when: Conditions::default(),
        env: vec!["DOCS".into(), "VERCEL_ENV".into(), "SITE".into()],
    }];
    let env =
        values(&[("DOCS", "https://docs.example"), ("DATABASE_URL", "postgres://secret"), ("SITE", "mine")]);
    let vercel =
        [("VERCEL_ENV".to_owned(), "preview".to_owned()), ("SITE".to_owned(), "vercel's".to_owned())];
    keep(data.path(), "prj_1", "rev_1", &spec, &env, &vercel).unwrap();
    let path = data.path().join("builds/prj_1/rev_1.route-env.json");
    let kept: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    // The project's own value wins over Vercel's of the same name, as the app is given it.
    assert_eq!(
        kept,
        values(&[("DOCS", "https://docs.example"), ("SITE", "mine"), ("VERCEL_ENV", "preview")])
    );
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
}
