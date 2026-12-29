//! The clouds Weft creates servers in, a connected account, its sizes and its limit.

use super::*;

#[test]
fn reads_a_cloud_as_people_name_it() {
    assert_eq!(CloudKind::parse("DigitalOcean"), Ok(CloudKind::DigitalOcean));
    assert_eq!(CloudKind::parse("do"), Ok(CloudKind::DigitalOcean));
    assert_eq!(CloudKind::parse(" hetzner "), Ok(CloudKind::Hetzner));
    assert!(CloudKind::parse("aws").is_err());
    for kind in CloudKind::ALL {
        assert_eq!(CloudKind::parse(kind.as_str()), Ok(kind));
    }
}

#[test]
fn says_what_each_providers_token_may_do_in_its_own_words() {
    let needs = |kind: CloudKind| kind.token_needs();
    for scope in ["droplet:create", "droplet:delete", "sizes:read", "regions:read", "reserved_ip:update"] {
        assert!(needs(CloudKind::DigitalOcean).contains(scope), "{scope}");
    }
    assert!(needs(CloudKind::Hetzner).contains("Read & Write token of a project kept for Weft"));
    for action in ["compute.instance.Create", "compute.instance.Delete", "account.plan.List"] {
        assert!(needs(CloudKind::Vultr).contains(action), "{action}");
    }
}

#[test]
fn says_near_and_at_the_limit_with_the_command_that_raises_it() {
    let account = |max_servers| CloudAccount {
        team: TeamId::first(),
        kind: CloudKind::Hetzner,
        region: "fsn1".to_owned(),
        max_servers,
        scaling: ScalingMode::On,
        sealed_token: Vec::new(),
        created_at: Timestamp::from_millis(0),
        price: None,
        size: None,
    };
    assert_eq!(account(5).added("srv_a", 3), "added srv_a in hetzner");
    assert_eq!(
        account(5).added("srv_a", 4),
        "added srv_a in hetzner, near its limit: 4 of 5 servers, so one more and Weft adds no more; raise it \
         with `weft clouds limit hetzner 7`"
    );
    assert_eq!(
        account(1).added("srv_a", 1),
        "added srv_a in hetzner, which brings it to its limit of 1 server: raise it with `weft clouds limit \
         hetzner 3`"
    );
    assert_eq!(
        account(5).held(),
        "held at the limit of 5 servers in hetzner: raise it with `weft clouds limit hetzner 7`"
    );
    assert_eq!(
        [1, 5].map(|n| account(n).at_limit()),
        ["at the limit of 1 server", "at the limit of 5 servers"]
    );
    assert_eq!((account(99).raised(), account(100).raised()), (Some(100), None));
}

#[test]
fn an_account_makes_servers_of_the_size_picked_or_else_the_one_weft_picks() {
    let mut account = CloudAccount {
        team: TeamId::first(),
        kind: CloudKind::DigitalOcean,
        region: "sfo3".to_owned(),
        max_servers: 3,
        scaling: ScalingMode::On,
        sealed_token: Vec::new(),
        created_at: Timestamp::from_millis(0),
        price: None,
        size: None,
    };
    assert_eq!(account.size(), "s-2vcpu-4gb");
    account.size = Some(String::new());
    assert_eq!(account.size(), "s-2vcpu-4gb", "an empty size is none picked");
    account.size = Some("s-4vcpu-8gb".to_owned());
    assert_eq!(account.size(), "s-4vcpu-8gb");
}

#[test]
fn reads_a_size_as_the_provider_names_it_and_refuses_what_none_names() {
    assert_eq!(asked_size(""), Ok(None));
    assert_eq!(asked_size("   "), Ok(None));
    assert_eq!(asked_size(" S-4VCPU-8GB "), Ok(Some("s-4vcpu-8gb".to_owned())));
    assert_eq!(asked_size("cpx31"), Ok(Some("cpx31".to_owned())));
    assert_eq!(asked_size("vc2-2c-4gb"), Ok(Some("vc2-2c-4gb".to_owned())));
    for bad in ["s 2vcpu", "a/b", "cx22;drop", &"x".repeat(65)] {
        assert_eq!(asked_size(bad), Err(SizeError(bad.to_owned())), "{bad}");
    }
}

#[test]
fn near_is_one_server_short_of_the_limit_with_one_running() {
    let cases =
        [(0, 1, Headroom::Room), (1, 1, Headroom::AtLimit), (0, 2, Headroom::Room), (1, 2, Headroom::Near)];
    let more = [
        (3, 5, Headroom::Room),
        (4, 5, Headroom::Near),
        (5, 5, Headroom::AtLimit),
        (6, 5, Headroom::AtLimit),
    ];
    for (running, max, headroom) in cases.into_iter().chain(more) {
        assert_eq!(Headroom::of(running, max), headroom, "{running} of {max}");
    }
}

#[test]
fn a_server_weft_makes_has_an_x86_processor_in_every_cloud() {
    for kind in CloudKind::ALL {
        assert_eq!(kind.arch(), Arch::X86_64, "{}", kind.as_str());
    }
}
