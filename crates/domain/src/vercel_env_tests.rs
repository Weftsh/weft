use super::*;

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "preview.weft.app" };

fn slug(name: &str) -> ProjectSlug {
    ProjectSlug::parse(name).unwrap()
}

fn domain(name: &str) -> CustomDomain {
    CustomDomain::parse(name, &["weft.app", "preview.weft.app"]).unwrap()
}

fn get<'a>(vars: &'a [(String, String)], key: &str) -> Option<&'a str> {
    vars.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

#[test]
fn a_deploy_is_reached_at_its_branch_and_production_on_weft_without_a_domain_of_its_own() {
    let urls = DeployUrls::of(&slug("shop"), "feature/Login", &[], OURS);
    assert_eq!(urls.branch, "feature-login--shop.preview.weft.app");
    assert_eq!(urls.production, "shop.weft.app");
}

#[test]
fn production_is_the_shortest_custom_domain_as_vercel_picks_it() {
    let domains =
        [domain("www.shop.example"), domain("shop.example"), domain("b.example"), domain("a.example")];
    let urls = DeployUrls::of(&slug("shop"), "main", &domains, OURS);
    assert_eq!(urls.production, "a.example");
    assert_eq!(urls.branch, "main--shop.preview.weft.app");
}

#[test]
fn a_running_app_sees_every_variable_a_build_sees_but_ci() {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let urls = DeployUrls::of(&slug("shop"), "main", &[domain("shop.example")], OURS);
    let env = VercelEnv {
        production: true,
        project: "prj_1",
        deployment: "rev_1",
        repo: &repo,
        branch: "main",
        commit: Some("abc"),
        urls: Some(&urls),
    };
    let run = env.run();
    assert_eq!(get(&run, "VERCEL"), Some("1"));
    assert_eq!(get(&run, "CI"), None);
    assert_eq!(get(&run, "VERCEL_ENV"), Some("production"));
    assert_eq!(get(&run, "VERCEL_TARGET_ENV"), Some("production"));
    assert_eq!(get(&run, "VERCEL_PROJECT_ID"), Some("prj_1"));
    assert_eq!(get(&run, "VERCEL_DEPLOYMENT_ID"), Some("rev_1"));
    assert_eq!(get(&run, "VERCEL_GIT_REPO_OWNER"), Some("acme"));
    assert_eq!(get(&run, "VERCEL_GIT_REPO_SLUG"), Some("shop"));
    assert_eq!(get(&run, "VERCEL_GIT_COMMIT_REF"), Some("main"));
    assert_eq!(get(&run, "VERCEL_GIT_COMMIT_SHA"), Some("abc"));
    assert_eq!(get(&run, "VERCEL_URL"), Some("main--shop.preview.weft.app"));
    assert_eq!(get(&run, "VERCEL_BRANCH_URL"), Some("main--shop.preview.weft.app"));
    assert_eq!(get(&run, "VERCEL_PROJECT_PRODUCTION_URL"), Some("shop.example"));
    assert_eq!(get(&run, "VERCEL_REGION"), None);
    let build = env.build();
    assert_eq!(get(&build, "CI"), Some("1"));
    assert_eq!(build.len(), run.len() + 1);
    assert!(run.iter().all(|var| build.contains(var)));
}

#[test]
fn a_deploy_with_no_commit_or_urls_names_neither() {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let env = VercelEnv {
        production: false,
        project: "prj_1",
        deployment: "rev_1",
        repo: &repo,
        branch: "feature/login",
        commit: None,
        urls: None,
    };
    let build = env.build();
    assert_eq!(get(&build, "VERCEL_ENV"), Some("preview"));
    for missing in
        ["VERCEL_GIT_COMMIT_SHA", "VERCEL_URL", "VERCEL_BRANCH_URL", "VERCEL_PROJECT_PRODUCTION_URL"]
    {
        assert_eq!(get(&build, missing), None, "{missing}");
    }
}

fn revision(id: &str, branch: &str, commit: Option<&str>, status: RevisionStatus, at: u64) -> Revision {
    Revision {
        id: RevisionId::parse(id).unwrap(),
        project: crate::ids::ProjectId::parse("prj_1").unwrap(),
        branch: branch.to_owned(),
        environment: crate::env::EnvTarget::Production,
        commit: commit.map(ToOwned::to_owned),
        status,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        created_at: crate::time::Timestamp::from_millis(at),
    }
}

#[test]
fn the_previous_commit_is_the_branchs_newest_deploy_that_went_live() {
    let this = RevisionId::parse("rev_this").unwrap();
    let revisions = [
        revision("rev_old", "main", Some("old"), RevisionStatus::Ready, 1),
        revision("rev_live", "main", Some("live"), RevisionStatus::Ready, 3),
        revision("rev_failed", "main", Some("failed"), RevisionStatus::Failed, 4),
        revision("rev_skipped", "main", Some("skipped"), RevisionStatus::Skipped, 5),
        revision("rev_folder", "main", None, RevisionStatus::Ready, 6),
        revision("rev_other", "feature", Some("other"), RevisionStatus::Ready, 7),
        revision("rev_this", "main", Some("this"), RevisionStatus::Ready, 8),
    ];
    assert_eq!(previous_commit(&revisions, "main", &this).as_deref(), Some("live"));
    assert_eq!(previous_commit(&revisions, "feature", &this).as_deref(), Some("other"));
    assert_eq!(previous_commit(&revisions, "new", &this), None);
}
