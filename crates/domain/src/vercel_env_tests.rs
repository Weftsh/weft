use super::*;
use crate::ids::ProjectId;
use crate::names::project_scope;

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "preview.weft.app" };

fn scope() -> String {
    project_scope(&ProjectId::parse("prj_1").unwrap())
}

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
    let urls = DeployUrls::of(&slug("shop"), &ProjectId::parse("prj_1").unwrap(), "feature/Login", &[], OURS);
    assert_eq!(urls.branch, format!("feature-login--shop-{}.preview.weft.app", scope()));
    assert_eq!(urls.production, format!("shop-{}.weft.app", scope()));
}

#[test]
fn production_is_the_shortest_custom_domain_as_vercel_picks_it() {
    let domains =
        [domain("www.shop.example"), domain("shop.example"), domain("b.example"), domain("a.example")];
    let urls = DeployUrls::of(&slug("shop"), &ProjectId::parse("prj_1").unwrap(), "main", &domains, OURS);
    assert_eq!(urls.production, "a.example");
    assert_eq!(urls.branch, format!("main--shop-{}.preview.weft.app", scope()));
}

#[test]
fn a_running_app_sees_every_variable_a_build_sees_but_ci() {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let urls = DeployUrls::of(
        &slug("shop"),
        &ProjectId::parse("prj_1").unwrap(),
        "main",
        &[domain("shop.example")],
        OURS,
    );
    let env = VercelEnv {
        production: true,
        project: "prj_1",
        deployment: "rev_1",
        repo: &repo,
        branch: "main",
        commit: Some("abc"),
        note: None,
        github: None,
        urls: Some(&urls),
        related: None,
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
    let preview = format!("main--shop-{}.preview.weft.app", scope());
    assert_eq!(get(&run, "VERCEL_URL"), Some(preview.as_str()));
    assert_eq!(get(&run, "VERCEL_BRANCH_URL"), Some(preview.as_str()));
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
        note: None,
        github: None,
        urls: None,
        related: None,
    };
    let build = env.build();
    assert_eq!(get(&build, "VERCEL_ENV"), Some("preview"));
    for missing in [
        "VERCEL_GIT_COMMIT_SHA",
        "VERCEL_GIT_COMMIT_MESSAGE",
        "VERCEL_GIT_COMMIT_AUTHOR_NAME",
        "VERCEL_GIT_REPO_ID",
        "VERCEL_GIT_PULL_REQUEST_ID",
        "VERCEL_URL",
        "VERCEL_BRANCH_URL",
        "VERCEL_PROJECT_PRODUCTION_URL",
    ] {
        assert_eq!(get(&build, missing), None, "{missing}");
    }
}

#[test]
fn a_commit_that_says_who_made_it_and_why_tells_the_build_and_the_app_and_their_prefixed_copies() {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let urls = DeployUrls::of(&slug("shop"), &ProjectId::parse("prj_1").unwrap(), "main", &[], OURS);
    let note = CommitNote::new("Fix the cart [skip deploy]\n\nIt dropped the last item.\n", "Ada Lovelace");
    let env = VercelEnv {
        production: true,
        project: "prj_1",
        deployment: "rev_1",
        repo: &repo,
        branch: "main",
        commit: Some("abc"),
        note: Some(&note),
        github: None,
        urls: Some(&urls),
        related: None,
    };
    for vars in [env.run(), env.build()] {
        let message = get(&vars, "VERCEL_GIT_COMMIT_MESSAGE");
        assert_eq!(message, Some("Fix the cart [skip deploy]\n\nIt dropped the last item."));
        assert_eq!(get(&vars, "VERCEL_GIT_COMMIT_AUTHOR_NAME"), Some("Ada Lovelace"));
    }
    let copies = prefixed("NEXT_PUBLIC_", &env.build());
    assert_eq!(get(&copies, "NEXT_PUBLIC_VERCEL_GIT_COMMIT_AUTHOR_NAME"), Some("Ada Lovelace"));
    assert!(
        get(&copies, "NEXT_PUBLIC_VERCEL_GIT_COMMIT_MESSAGE").is_some_and(|m| m.starts_with("Fix the cart"))
    );
}

#[test]
fn what_github_said_of_a_push_tells_the_build_and_the_app_and_a_branch_with_no_pull_request_says_so_empty() {
    let repo = RepoRef::parse("acme/shop").unwrap();
    let urls = DeployUrls::of(&slug("shop"), &ProjectId::parse("prj_1").unwrap(), "feature/login", &[], OURS);
    let said = GitHubIds::new(Some(117_716_146), Some("ada"), Some(7));
    let env = VercelEnv {
        production: false,
        project: "prj_1",
        deployment: "rev_1",
        repo: &repo,
        branch: "feature/login",
        commit: Some("abc"),
        note: None,
        github: Some(&said),
        urls: Some(&urls),
        related: None,
    };
    for vars in [env.run(), env.build()] {
        assert_eq!(get(&vars, "VERCEL_GIT_REPO_ID"), Some("117716146"));
        assert_eq!(get(&vars, "VERCEL_GIT_COMMIT_AUTHOR_LOGIN"), Some("ada"));
        assert_eq!(get(&vars, "VERCEL_GIT_PULL_REQUEST_ID"), Some("7"));
    }
    assert_eq!(
        get(&prefixed("NEXT_PUBLIC_", &env.build()), "NEXT_PUBLIC_VERCEL_GIT_PULL_REQUEST_ID"),
        Some("7")
    );
    let repo_only = GitHubIds::new(Some(117_716_146), None, None);
    let vars = VercelEnv { github: Some(&repo_only), ..env }.build();
    assert_eq!(get(&vars, "VERCEL_GIT_PULL_REQUEST_ID"), Some(""));
    assert_eq!(get(&vars, "VERCEL_GIT_COMMIT_AUTHOR_LOGIN"), None);
    let vars = VercelEnv { github: None, ..env }.build();
    for name in ["VERCEL_GIT_REPO_ID", "VERCEL_GIT_COMMIT_AUTHOR_LOGIN", "VERCEL_GIT_PULL_REQUEST_ID"] {
        assert_eq!(get(&vars, name), None, "{name}");
    }
}

#[test]
fn related_projects_reach_the_build_and_the_app_and_never_a_frameworks_client_code() {
    let repo = RepoRef::parse("acme/web").unwrap();
    let urls = DeployUrls::of(&slug("web"), &ProjectId::parse("prj_1").unwrap(), "feature/cart", &[], OURS);
    let related =
        r#"[{"project":{"id":"prj_2","name":"api"},"production":{"alias":"api.weft.test"},"preview":{}}]"#;
    let env = VercelEnv {
        production: false,
        project: "prj_1",
        deployment: "rev_1",
        repo: &repo,
        branch: "feature/cart",
        commit: Some("abc"),
        note: None,
        github: None,
        urls: Some(&urls),
        related: Some(related),
    };
    for vars in [env.run(), env.build()] {
        assert_eq!(get(&vars, "VERCEL_RELATED_PROJECTS"), Some(related));
    }
    assert_eq!(get(&prefixed("NEXT_PUBLIC_", &env.build()), "NEXT_PUBLIC_VERCEL_RELATED_PROJECTS"), None);
    assert_eq!(get(&VercelEnv { related: None, ..env }.run(), "VERCEL_RELATED_PROJECTS"), None);
}

fn revision(id: &str, branch: &str, commit: Option<&str>, status: RevisionStatus, at: u64) -> Revision {
    Revision {
        id: RevisionId::parse(id).unwrap(),
        project: crate::ids::ProjectId::parse("prj_1").unwrap(),
        branch: branch.to_owned(),
        environment: crate::env::EnvTarget::Production,
        commit: commit.map(ToOwned::to_owned),
        commit_message: None,
        status,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        promoted_from: None,
        stops: 0,
        removed: None,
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

fn pairs(vars: &[(&str, &str)]) -> Vec<(String, String)> {
    vars.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

#[test]
fn each_framework_vercel_prefixes_for_has_its_prefix_and_others_have_none() {
    for (framework, prefix) in [
        ("nextjs", Some("NEXT_PUBLIC_")),
        ("blitzjs", Some("NEXT_PUBLIC_")),
        ("nuxtjs", Some("NUXT_ENV_")),
        ("astro", Some("PUBLIC_")),
        ("gatsby", Some("GATSBY_")),
        ("create-react-app", Some("REACT_APP_")),
        ("vite", Some("VITE_")),
        ("solidstart", Some("VITE_")),
        ("vue", Some("VUE_APP_")),
        ("redwoodjs", Some("REDWOOD_ENV_")),
        ("sanity", Some("SANITY_STUDIO_")),
        // Weft builds every SvelteKit as Kit 1 and later, which Vercel calls `sveltekit-1` and gives no prefix.
        ("sveltekit", None),
        ("sveltekit-1", None),
        ("remix", None),
        // Hydrogen 2, which Vercel finds as Remix: its `hydrogen`, with `PUBLIC_`, is Hydrogen 1's preset.
        ("hydrogen", None),
        ("react-router", None),
        ("nitro", None),
        ("node", None),
        ("express", None),
        ("other", None),
    ] {
        assert_eq!(env_prefix(framework), prefix, "{framework}");
    }
}

#[test]
fn copies_the_deploys_own_variables_under_the_frameworks_prefix_as_vercel_does() {
    let preview = format!("main--shop-{}.preview.weft.app", scope());
    let env = pairs(&[
        ("VERCEL", "1"),
        ("CI", "1"),
        ("VERCEL_ENV", "preview"),
        ("VERCEL_URL", preview.as_str()),
        ("VERCEL_PROJECT_PRODUCTION_URL", "shop.example"),
        ("VERCEL_GIT_COMMIT_SHA", "abc"),
        ("VERCEL_ANALYTICS_ID", "kept-apart"),
        ("DATABASE_URL", "postgres://db"),
    ]);
    let copies = prefixed("NEXT_PUBLIC_", &env);
    assert_eq!(get(&copies, "NEXT_PUBLIC_VERCEL_URL"), Some(preview.as_str()));
    assert_eq!(get(&copies, "NEXT_PUBLIC_VERCEL_ENV"), Some("preview"));
    assert_eq!(get(&copies, "NEXT_PUBLIC_VERCEL_PROJECT_PRODUCTION_URL"), Some("shop.example"));
    assert_eq!(get(&copies, "NEXT_PUBLIC_VERCEL_GIT_COMMIT_SHA"), Some("abc"));
    assert_eq!(get(&copies, "TURBO_CI_VENDOR_ENV_KEY"), Some("NEXT_PUBLIC_VERCEL_"));
    for never in [
        "NEXT_PUBLIC_VERCEL",
        "NEXT_PUBLIC_CI",
        "NEXT_PUBLIC_VERCEL_ANALYTICS_ID",
        "NEXT_PUBLIC_DATABASE_URL",
    ] {
        assert_eq!(get(&copies, never), None, "{never} is not one Vercel copies");
    }
}

#[test]
fn never_copies_over_a_variable_the_build_already_has() {
    let preview = format!("main--shop-{}.preview.weft.app", scope());
    let env = pairs(&[
        ("VERCEL_URL", preview.as_str()),
        ("VERCEL_ENV", "preview"),
        ("NEXT_PUBLIC_VERCEL_URL", "mine.example"),
    ]);
    let copies = prefixed("NEXT_PUBLIC_", &env);
    assert_eq!(get(&copies, "NEXT_PUBLIC_VERCEL_URL"), None, "the build's own stays as it is");
    assert_eq!(get(&copies, "NEXT_PUBLIC_VERCEL_ENV"), Some("preview"));
}

#[test]
fn copies_nothing_where_the_deploy_has_no_url() {
    // A control plane from before decision 0139 sends none, and Vercel copies only once `VERCEL_URL` is set.
    let env = pairs(&[("VERCEL", "1"), ("VERCEL_ENV", "preview"), ("VERCEL_GIT_COMMIT_SHA", "abc")]);
    assert!(prefixed("NEXT_PUBLIC_", &env).is_empty());
}
