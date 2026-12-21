use std::time::Duration;

use weft_application::BuildPolicy;
use weft_domain::DiskFloor;

use super::*;

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let pairs: Vec<(String, String)> =
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    move |key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn required() -> [(&'static str, &'static str); 3] {
    [("WEFT_CONTROL_PLANE", "https://cp.example"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")]
}

#[test]
fn needs_a_control_plane_a_token_and_a_server_id() {
    let ok = Config::from_env(env(&[
        ("WEFT_CONTROL_PLANE", "https://cp.example/"),
        ("WEFT_AGENT_TOKEN", "t"),
        ("WEFT_SERVER_ID", "srv_1"),
    ]))
    .unwrap();
    assert_eq!((ok.control_plane.as_str(), ok.poll.as_secs()), ("https://cp.example", 5));
    assert_eq!(Config::from_env(env(&[])), Err(ConfigError::Missing("WEFT_SERVER_ID")));
    let bad = Config::from_env(env(&[("WEFT_SERVER_ID", "Bad Id")]));
    assert_eq!(bad, Err(ConfigError::BadServer("Bad Id".to_owned())));
    assert_eq!(ok.memory_mb, None, "the server's own memory, unless told otherwise");
}

#[test]
fn never_shows_its_token() {
    let config = Config::from_env(env(&[
        ("WEFT_CONTROL_PLANE", "https://cp.example"),
        ("WEFT_AGENT_TOKEN", "the-agents-own-token"),
        ("WEFT_SERVER_ID", "srv_1"),
    ]))
    .unwrap();
    let shown = format!("{config:?} {config:#?} {:?}", Ok::<_, ConfigError>(config.clone()));
    assert!(!shown.contains("the-agents-own-token"), "{shown}");
    assert!(shown.contains("srv_1") && shown.contains("https://cp.example"), "{shown}");
}

#[test]
fn default_build_timeout_matches_the_control_planes_attempt_budget() {
    let budget = BuildPolicy::default().attempt_budget();
    assert_eq!(budget, Duration::from_secs(60 * 60), "WEF-80: lease budget is one hour");
    let config = Config::from_env(env(&required())).unwrap();
    assert_eq!(
        config.build_timeout, budget,
        "unset WEFT_BUILD_TIMEOUT_SECONDS must equal BuildPolicy::default().attempt_budget(), not undercut it"
    );
}

#[test]
fn build_timeout_takes_an_explicit_override_and_refuses_a_non_number() {
    let with = |timeout: &'static str| {
        let mut pairs = required().to_vec();
        pairs.push(("WEFT_BUILD_TIMEOUT_SECONDS", timeout));
        Config::from_env(env(&pairs))
    };
    assert_eq!(with("120").map(|c| c.build_timeout), Ok(Duration::from_secs(120)));
    assert_eq!(with("0").map(|c| c.build_timeout), Ok(Duration::from_secs(0)));
    assert_eq!(with("soon"), Err(ConfigError::BadSeconds("WEFT_BUILD_TIMEOUT_SECONDS")));
    assert_eq!(with("1.5"), Err(ConfigError::BadSeconds("WEFT_BUILD_TIMEOUT_SECONDS")));
}

#[test]
fn offers_placement_only_the_memory_it_is_told_to() {
    let base = required();
    let with = |memory: &'static str| {
        let mut pairs = base.to_vec();
        pairs.push(("WEFT_MEMORY_MB", memory));
        Config::from_env(env(&pairs))
    };
    assert_eq!(with("3072").map(|c| c.memory_mb), Ok(Some(3072)));
    assert_eq!(with("3 GB"), Err(ConfigError::BadMemory));
}

#[test]
fn keeps_the_disk_floor_it_is_told_to_and_refuses_one_that_is_not_a_percent() {
    let base =
        [("WEFT_CONTROL_PLANE", "https://cp.example"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "s")];
    assert_eq!(Config::from_env(env(&base)).map(|c| c.disk_floor), Ok(DiskFloor::DEFAULT));
    let with = |floor: &'static str| {
        let mut pairs = base.to_vec();
        pairs.push(("WEFT_DISK_FLOOR", floor));
        Config::from_env(env(&pairs)).map(|c| c.disk_floor.space_percent())
    };
    assert_eq!(with("20%"), Ok(20));
    assert!(matches!(with("90"), Err(ConfigError::BadDiskFloor(_))));
}

#[test]
fn offers_the_autoscaler_only_the_processors_it_is_told_to() {
    let base = required();
    assert_eq!(Config::from_env(env(&base)).map(|c| c.cpus), Ok(None), "the system's, unless told");
    let with = |cpus: &'static str| {
        let mut pairs = base.to_vec();
        pairs.push(("WEFT_CPUS", cpus));
        Config::from_env(env(&pairs)).map(|c| c.cpus)
    };
    assert_eq!(with("2"), Ok(Some(2)));
    assert_eq!(with("0"), Err(ConfigError::BadCpus));
    assert_eq!(with("two"), Err(ConfigError::BadCpus));
}

#[test]
fn runs_apps_in_containers_where_it_can_unless_told() {
    let base = required();
    let with = |runtime: &'static str| {
        let mut pairs = base.to_vec();
        pairs.push(("WEFT_RUNTIME", runtime));
        Config::from_env(env(&pairs)).map(|c| c.runtime)
    };
    assert_eq!(Config::from_env(env(&base)).map(|c| c.runtime), Ok(RuntimeChoice::Either));
    assert_eq!(with("containers"), Ok(RuntimeChoice::Containers));
    assert_eq!(with("processes"), Ok(RuntimeChoice::Processes));
    assert_eq!(with("gvisor"), Ok(RuntimeChoice::Gvisor));
    let platform = [&base[..], &[("WEFT_GVISOR_PLATFORM", " ptrace ")]].concat();
    assert_eq!(Config::from_env(env(&platform)).map(|c| c.gvisor_platform), Ok(Some("ptrace".to_owned())));
    assert_eq!(with("docker"), Err(ConfigError::BadRuntime("docker".to_owned())));
}

#[test]
fn takes_the_public_address_it_is_given_and_refuses_a_name() {
    let base = [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
    let with = |address: &str| {
        let mut pairs = base.to_vec();
        pairs.push(("WEFT_PUBLIC_ADDRESS", address));
        Config::from_env(env(&pairs))
    };
    assert_eq!(Config::from_env(env(&base)).map(|c| c.public_address), Ok(None));
    assert_eq!(with("203.0.113.7").map(|c| c.public_address), Ok(Some("203.0.113.7".parse().unwrap())));
    assert_eq!(with("2001:db8::7").map(|c| c.public_address), Ok(Some("2001:db8::7".parse().unwrap())));
    assert_eq!(with("server.example.com"), Err(ConfigError::BadAddress("server.example.com".to_owned())));
}

#[test]
fn takes_screenshots_with_the_pinned_chrome_unless_told_otherwise() {
    let base = [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
    let with = |image: &str| {
        let mut pairs = base.to_vec();
        pairs.push(("WEFT_SCREENSHOT_IMAGE", image));
        Config::from_env(env(&pairs)).map(|c| c.screenshot_image)
    };
    let pinned = Config::from_env(env(&base)).unwrap().screenshot_image.unwrap();
    assert!(pinned.contains("chromedp/headless-shell") && pinned.contains("@sha256:"), "{pinned}");
    assert_eq!(with("zenika/alpine-chrome:124"), Ok(Some("zenika/alpine-chrome:124".to_owned())));
    assert_eq!(with(""), Ok(None), "set empty, none are taken");
}

#[test]
fn builds_ruby_sites_on_the_pinned_ruby_image_unless_told_otherwise() {
    let base = [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
    let with = |image: &str| {
        let mut pairs = base.to_vec();
        pairs.push(("WEFT_RUBY_IMAGE", image));
        Config::from_env(env(&pairs)).map(|c| c.ruby_image)
    };
    let pinned = Config::from_env(env(&base)).unwrap().ruby_image.unwrap();
    assert!(pinned.starts_with("docker.io/library/ruby:3.3.") && pinned.contains("@sha256:"), "{pinned}");
    assert_eq!(with(" ruby:3.4 "), Ok(Some("ruby:3.4".to_owned())));
    assert_eq!(with(""), Ok(None), "set empty, Ruby's sites cannot build");
}

#[test]
fn fetches_runtimes_from_nodejs_org_and_npm_unless_told_where_or_told_not_to() {
    let base = [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
    let with = |pairs: &[(&'static str, &'static str)]| {
        let mut all = base.to_vec();
        all.extend_from_slice(pairs);
        let config = Config::from_env(env(&all)).unwrap();
        (config.node_dist, config.npm_registry)
    };
    let (dist, registry) = with(&[]);
    assert_eq!(dist.as_deref(), Some("https://nodejs.org/dist"));
    assert_eq!(registry, "https://registry.npmjs.org");
    let mirror =
        with(&[("WEFT_NODE_DIST", "file:///srv/dist"), ("WEFT_NPM_REGISTRY", "https://npm.acme.test")]);
    assert_eq!(mirror, (Some("file:///srv/dist".to_owned()), "https://npm.acme.test".to_owned()));
    assert_eq!(with(&[("WEFT_NODE_DIST", "")]).0, None, "set empty, builds use the server's own runtimes");
}

#[test]
fn fetches_hugo_and_zola_from_github_unless_told_where() {
    let base = [("WEFT_CONTROL_PLANE", "http://cp"), ("WEFT_AGENT_TOKEN", "t"), ("WEFT_SERVER_ID", "srv_1")];
    let config = Config::from_env(env(&base)).unwrap();
    assert_eq!(
        (config.github_releases.as_str(), config.github_api.as_str()),
        ("https://github.com", "https://api.github.com")
    );
    let mut told = base.to_vec();
    told.extend([
        ("WEFT_GITHUB_RELEASES", " file:///srv/github "),
        ("WEFT_GITHUB_API", "file:///srv/github-api"),
    ]);
    let config = Config::from_env(env(&told)).unwrap();
    assert_eq!(
        (config.github_releases.as_str(), config.github_api.as_str()),
        ("file:///srv/github", "file:///srv/github-api")
    );
}
