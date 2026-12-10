use proptest::prelude::*;

use super::*;

fn id(text: &str) -> ProjectId {
    ProjectId::parse(text).unwrap()
}

fn slug(text: &str) -> ProjectSlug {
    ProjectSlug::parse(text).unwrap()
}

fn network(name: &str, projects: &[&str], previews_reach_production: bool) -> Network {
    let mut network = Network::new(TeamId::first(), NetworkName::parse(name).unwrap());
    network.apply(NetworkChange::Add(projects.iter().map(|p| id(p)).collect())).unwrap();
    network.apply(NetworkChange::PreviewsReachProduction(previews_reach_production)).unwrap();
    network
}

fn branches(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn preview(branch: &str) -> Side {
    Side::Preview(branch.to_owned())
}

#[test]
fn production_reaches_a_peers_production() {
    let networks = [network("shop", &["web", "api"], false)];
    let previews = branches(&[]);
    let target = Target { project: &id("api"), production: true, previews: &previews };
    assert_eq!(reach(&networks, &id("web"), &Side::Production, target), Ok(Side::Production));
}

#[test]
fn refuses_a_project_no_network_shares() {
    let networks = [network("shop", &["web", "api"], true)];
    let previews = branches(&["main"]);
    let target = Target { project: &id("api"), production: true, previews: &previews };
    let refused = reach(&networks, &id("admin"), &Side::Production, target).unwrap_err();
    assert_eq!(refused, Refused::NoNetwork);
    assert_eq!(refused.status(), 403);
    assert_eq!(
        refused.why(&slug("admin"), &slug("api"), &Side::Production),
        "admin shares no network with api."
    );
}

#[test]
fn two_networks_with_one_project_in_both_do_not_join_the_others() {
    let networks =
        [network("shop", &["web", "api"], false), network("back-office", &["admin", "api"], false)];
    let previews = branches(&[]);
    let admin = Target { project: &id("admin"), production: true, previews: &previews };
    let api = Target { project: &id("api"), production: true, previews: &previews };
    assert_eq!(reach(&networks, &id("web"), &Side::Production, admin), Err(Refused::NoNetwork));
    assert_eq!(reach(&networks, &id("admin"), &Side::Production, api), Ok(Side::Production));
}

#[test]
fn a_project_reaches_itself_without_a_network() {
    let previews = branches(&["feature/cart"]);
    let target = Target { project: &id("web"), production: true, previews: &previews };
    assert_eq!(reach(&[], &id("web"), &Side::Production, target), Ok(Side::Production));
    assert_eq!(reach(&[], &id("web"), &preview("feature/cart"), target), Ok(preview("feature/cart")));
}

#[test]
fn a_preview_reaches_the_same_branch_s_preview() {
    let networks = [network("shop", &["web", "api"], false)];
    let previews = branches(&["feature/cart", "feature/other"]);
    let target = Target { project: &id("api"), production: true, previews: &previews };
    assert_eq!(reach(&networks, &id("web"), &preview("feature/cart"), target), Ok(preview("feature/cart")));
}

#[test]
fn a_preview_with_no_partner_is_kept_from_production() {
    let networks = [network("shop", &["web", "api"], false)];
    let previews = branches(&["feature/other"]);
    let target = Target { project: &id("api"), production: true, previews: &previews };
    let side = preview("feature/cart");
    let refused = reach(&networks, &id("web"), &side, target).unwrap_err();
    assert_eq!(refused.status(), 503);
    assert_eq!(
        refused.why(&slug("web"), &slug("api"), &side),
        "api has no preview of feature/cart, and shop keeps previews from production."
    );
}

#[test]
fn a_network_that_lets_previews_reach_production_sends_them_there() {
    let networks = [network("shop", &["web", "api"], false), network("all", &["web", "api"], true)];
    let previews = branches(&[]);
    let target = Target { project: &id("api"), production: true, previews: &previews };
    assert_eq!(reach(&networks, &id("web"), &preview("feature/cart"), target), Ok(Side::Production));
    let nothing = Target { project: &id("api"), production: false, previews: &previews };
    let side = preview("feature/cart");
    let refused = reach(&networks, &id("web"), &side, nothing).unwrap_err();
    assert_eq!(refused, Refused::NotDeployed);
    assert_eq!(
        refused.why(&slug("web"), &slug("api"), &side),
        "api has no preview of feature/cart and nothing in production yet."
    );
}

#[test]
fn production_is_refused_while_the_target_has_none() {
    let networks = [network("shop", &["web", "api"], false)];
    let previews = branches(&["feature/cart"]);
    let target = Target { project: &id("api"), production: false, previews: &previews };
    let refused = reach(&networks, &id("web"), &Side::Production, target).unwrap_err();
    assert_eq!(
        refused.why(&slug("web"), &slug("api"), &Side::Production),
        "api has nothing in production yet."
    );
}

#[test]
fn a_network_holds_at_most_its_limit_and_is_left_as_it_was() {
    let mut network = network("shop", &["web"], false);
    let many = (0..MAX_PROJECTS).map(|n| id(&format!("p{n}"))).collect();
    assert_eq!(network.apply(NetworkChange::Add(many)), Err(NetworkError::TooManyProjects));
    assert_eq!(network.projects.len(), 1);
    network.apply(NetworkChange::Remove(id("web"))).unwrap();
    assert!(network.projects.is_empty());
}

#[test]
fn network_names_follow_project_names_rules() {
    for good in ["shop", "back-office", "a1"] {
        assert_eq!(NetworkName::parse(good).unwrap().as_str(), good);
    }
    for bad in ["", "Shop", "1shop", "shop-", "back--office", "shop.internal", &"a".repeat(31)] {
        assert_eq!(NetworkName::parse(bad), Err(NetworkError::BadName), "{bad}");
    }
}

#[test]
fn reads_the_project_an_internal_name_calls() {
    assert_eq!(internal_target("api.internal"), Some(slug("api")));
    assert_eq!(internal_target("API.Internal:80"), Some(slug("api")));
    assert_eq!(internal_target("api.internal:8080"), Some(slug("api")));
    assert_eq!(internal_target("api.weft.app"), None);
    assert_eq!(internal_target("a.b.internal"), None);
    assert_eq!(internal_target(".internal"), None);
    assert_eq!(internal_target("feature--api.internal"), None);
}

#[test]
fn names_the_caller_as_vercel_s_tokens_do() {
    let team = TeamId::parse("team_acme").unwrap();
    assert_eq!(
        caller_subject(&team, &slug("web"), &Side::Production),
        "team:team_acme:project:web:environment:production"
    );
    assert_eq!(
        caller_subject(&team, &slug("web"), &preview("x")),
        "team:team_acme:project:web:environment:preview"
    );
}

fn arbitrary_networks() -> impl Strategy<Value = Vec<Network>> {
    let members = proptest::collection::btree_set(0..5_u8, 0..4);
    proptest::collection::vec((members, any::<bool>()), 0..4).prop_map(|nets| {
        nets.into_iter()
            .enumerate()
            .map(|(n, (members, open))| {
                let names: Vec<String> = members.iter().map(|m| format!("p{m}")).collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                network(&format!("n{n}"), &names, open)
            })
            .collect()
    })
}

proptest! {
    /// A call reaches a target only where a network holds both or it calls itself, and a preview reaches production
    /// only where one of those networks says it may; production never reaches a preview.
    #[test]
    fn never_crosses_a_network_or_sends_a_preview_to_production_unasked(
        networks in arbitrary_networks(),
        caller in 0..5_u8,
        target in 0..5_u8,
        branch in prop_oneof![Just(None), Just(Some("a")), Just(Some("b"))],
        production in any::<bool>(),
        previews in proptest::collection::btree_set(prop_oneof![Just("a".to_owned()), Just("b".to_owned())], 0..3),
    ) {
        let (caller, target_id) = (id(&format!("p{caller}")), id(&format!("p{target}")));
        let side = branch.map_or(Side::Production, preview);
        let target = Target { project: &target_id, production, previews: &previews };
        let shared: Vec<&Network> = networks.iter().filter(|n| n.holds(&caller, &target_id)).collect();
        match reach(&networks, &caller, &side, target) {
            Ok(reached) => {
                prop_assert!(caller == target_id || !shared.is_empty());
                match (&side, &reached) {
                    (Side::Preview(_), Side::Production) => {
                        prop_assert!(shared.iter().any(|n| n.previews_reach_production));
                        prop_assert!(production);
                    }
                    (Side::Preview(asked), Side::Preview(got)) => prop_assert_eq!(asked, got),
                    (Side::Production, Side::Production) => prop_assert!(production),
                    (Side::Production, Side::Preview(_)) => prop_assert!(false, "production reached a preview"),
                }
            }
            Err(Refused::NoNetwork) => prop_assert!(caller != target_id && shared.is_empty()),
            Err(_) => prop_assert!(caller == target_id || !shared.is_empty()),
        }
    }
}
