//! The size of the servers an account makes: picked, kept, listed, and used when a server is made.

use weft_adapter_fakes::{FakeCloud, ManualClock, MemoryClouds, SequentialIds, TestSealer};
use weft_domain::{CloudKind, MonthlyPrice, TeamId};
use weft_ports::{CloudStore, OfferedSize};
use weft_testkit::block_on;

use crate::cloud_errors::CloudError;
use crate::cloud_tokens::AccountAsked;
use crate::clouds::Clouds;
use crate::server_install::test_release;

struct World {
    team: TeamId,
    store: MemoryClouds,
    sealer: TestSealer,
    ids: SequentialIds,
    clock: ManualClock,
    cloud: FakeCloud,
}

fn size(slug: &str, vcpus: u32, memory_mb: u32, disk_gb: u32, euros: &str) -> OfferedSize {
    OfferedSize {
        slug: slug.to_owned(),
        vcpus,
        memory_mb,
        disk_gb,
        price: MonthlyPrice::from_decimal(euros, "EUR"),
    }
}

fn world() -> World {
    World {
        team: TeamId::first(),
        store: MemoryClouds::default(),
        sealer: TestSealer::default(),
        ids: SequentialIds::default(),
        clock: ManualClock::at(5),
        cloud: FakeCloud::for_token("provider-token")
            .offering("cx22", &["fra1", "fsn1"])
            .offering("cx32", &["fra1", "fsn1"])
            .offering("cx42", &["fsn1"])
            .describing(vec![
                size("cx22", 2, 4096, 40, "4.51"),
                size("cx32", 4, 8192, 80, "8.49"),
                size("cx42", 8, 16384, 160, "16.49"),
            ]),
    }
}

impl World {
    fn clouds(&self) -> Clouds<'_, MemoryClouds, TestSealer, SequentialIds, ManualClock> {
        Clouds {
            team: &self.team,
            store: &self.store,
            sealer: &self.sealer,
            ids: &self.ids,
            clock: &self.clock,
        }
    }

    fn connect(&self, region: &str, size: Option<&str>) -> Result<weft_domain::CloudAccount, CloudError> {
        let token = "provider-token";
        let asked = AccountAsked { region, max_servers: "3", token, size, leave_servers: false };
        let offered = block_on(self.clouds().offered(&self.cloud, CloudKind::Hetzner, &asked))?;
        block_on(self.clouds().connect_as(&self.cloud, CloudKind::Hetzner, &asked, offered, &[]))
    }

    fn stored_size(&self) -> Option<String> {
        block_on(self.store.accounts(&self.team))
            .unwrap()
            .into_iter()
            .find(|a| a.kind == CloudKind::Hetzner)
            .unwrap()
            .size
    }

    /// Makes a server and says the size the provider was asked for.
    fn made_size(&self) -> String {
        let (_, machine) =
            block_on(self.clouds().create_server(&self.cloud, CloudKind::Hetzner, &test_release(), None))
                .unwrap();
        self.cloud.size_made(&machine.name).unwrap()
    }
}

#[test]
fn an_account_left_alone_makes_servers_of_the_size_weft_picks() {
    let world = world();
    let account = world.connect("fra1", None).unwrap();
    assert_eq!((account.size.as_deref(), account.size()), (None, "cx22"));
    assert_eq!(world.made_size(), "cx22");
    // Asking for the size Weft picks, or for nothing, is the same.
    assert_eq!(world.connect("fra1", Some("")).unwrap().size(), "cx22");
    assert_eq!(world.connect("fra1", Some("CX22")).unwrap().size(), "cx22");
}

#[test]
fn a_picked_size_is_kept_and_every_server_made_there_is_of_it() {
    let world = world();
    let account = world.connect("fra1", Some(" cx32 ")).unwrap();
    assert_eq!((account.size.as_deref(), account.size()), (Some("cx32"), "cx32"));
    assert_eq!(world.stored_size().as_deref(), Some("cx32"));
    assert_eq!(world.made_size(), "cx32", "provisioning uses the picked size");
    assert_eq!(world.made_size(), "cx32", "and so does every later server, as the autoscaler makes them");
}

#[test]
fn connecting_again_keeps_the_size_unless_another_is_asked() {
    let world = world();
    world.connect("fra1", Some("cx32")).unwrap();
    assert_eq!(world.connect("fra1", None).unwrap().size(), "cx32", "a new token keeps the size");
    assert_eq!(world.connect("fra1", Some("cx22")).unwrap().size(), "cx22");
    assert_eq!(world.stored_size(), Some("cx22".to_owned()));
}

/// What the provider offers is read before the team's edge lock is waited for, so another request may come between.
#[test]
fn connecting_again_keeps_the_size_picked_while_it_waited() {
    let world = world();
    world.connect("fra1", None).unwrap();
    let asked = AccountAsked {
        region: "fra1",
        max_servers: "3",
        token: "provider-token",
        size: None,
        leave_servers: false,
    };
    let offered = block_on(world.clouds().offered(&world.cloud, CloudKind::Hetzner, &asked)).unwrap();
    block_on(world.clouds().set_size(&world.cloud, CloudKind::Hetzner, "cx32")).unwrap();
    let clouds = world.clouds();
    let connected = clouds.connect_as(&world.cloud, CloudKind::Hetzner, &asked, offered, &[]);
    assert_eq!(block_on(connected).unwrap().size(), "cx32");
    assert_eq!(world.stored_size().as_deref(), Some("cx32"));
}

#[test]
fn refuses_a_size_the_provider_does_not_make_in_the_region_and_keeps_nothing() {
    let world = world();
    // cx42 is made in fsn1, not in fra1.
    let refused = world.connect("fra1", Some("cx42")).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "`fra1` is not a region where hetzner makes Weft's servers (cx42): it has fsn1"
    );
    let bad = world.connect("fra1", Some("cx 32")).unwrap_err();
    assert!(matches!(bad, CloudError::InvalidSize(_)), "{bad:?}");
    assert!(block_on(world.store.accounts(&world.team)).unwrap().is_empty(), "nothing is kept");
    assert_eq!(world.connect("fsn1", Some("cx42")).unwrap().size(), "cx42");
}

#[test]
fn lists_the_sizes_offered_in_a_region_smallest_first_with_the_default_and_the_current() {
    let world = world();
    let before = block_on(world.clouds().sizes_for_token(
        &world.cloud,
        CloudKind::Hetzner,
        " FRA1 ",
        "provider-token",
    ))
    .unwrap();
    assert_eq!((before.region.as_str(), before.default, before.current.as_deref()), ("fra1", "cx22", None));
    let names: Vec<&str> = before.sizes.iter().map(|s| s.slug.as_str()).collect();
    assert!(names.contains(&"cx22") && names.contains(&"cx32"), "{names:?}");
    assert!(!names.contains(&"cx42"), "cx42 is not made in fra1: {names:?}");
    let cx32 = before.sizes.iter().find(|s| s.slug == "cx32").unwrap();
    assert_eq!((cx32.vcpus, cx32.memory_mb, cx32.disk_gb), (4, 8192, 80));
    assert!(before.sizes.windows(2).all(|w| w[0].memory_mb <= w[1].memory_mb), "smallest first");

    world.connect("fra1", Some("cx32")).unwrap();
    let after = block_on(world.clouds().sizes_of_account(&world.cloud, CloudKind::Hetzner)).unwrap();
    assert_eq!(after.current.as_deref(), Some("cx32"));
    let wrong = block_on(world.clouds().sizes_for_token(&world.cloud, CloudKind::Hetzner, "fra1", "wrong"));
    assert!(matches!(wrong, Err(CloudError::TokenRefused { .. })), "{wrong:?}");
    let nowhere =
        block_on(world.clouds().sizes_for_token(&world.cloud, CloudKind::Hetzner, "not a region", "x"));
    assert!(matches!(nowhere, Err(CloudError::InvalidRegion(_))), "{nowhere:?}");
    let none = world.clouds();
    let unconnected = block_on(none.sizes_of_account(&world.cloud, CloudKind::Vultr));
    assert_eq!(unconnected.unwrap_err(), CloudError::NotConnected("vultr"));
}

#[test]
fn changes_the_size_of_a_connected_account_for_the_servers_made_after() {
    let world = world();
    world.connect("fra1", None).unwrap();
    let first = {
        let (_, machine) =
            block_on(world.clouds().create_server(&world.cloud, CloudKind::Hetzner, &test_release(), None))
                .unwrap();
        machine.name
    };
    let changed = block_on(world.clouds().set_size(&world.cloud, CloudKind::Hetzner, "cx32")).unwrap();
    assert_eq!(changed.size(), "cx32");
    assert_eq!(world.stored_size().as_deref(), Some("cx32"));
    assert_eq!(world.cloud.size_made(&first).as_deref(), Some("cx22"), "one already made keeps its size");
    assert_eq!(world.made_size(), "cx32");

    let refused = block_on(world.clouds().set_size(&world.cloud, CloudKind::Hetzner, "cx42")).unwrap_err();
    assert!(matches!(&refused, CloudError::NoSuchSize { region, .. } if region == "fra1"), "{refused:?}");
    assert!(refused.to_string().contains("it offers"), "{refused}");
    assert_eq!(world.stored_size().as_deref(), Some("cx32"), "a refused change changes nothing");
    let bad = block_on(world.clouds().set_size(&world.cloud, CloudKind::Hetzner, "a b"));
    assert!(matches!(bad, Err(CloudError::InvalidSize(_))), "{bad:?}");

    let back = block_on(world.clouds().set_size(&world.cloud, CloudKind::Hetzner, "")).unwrap();
    assert_eq!((back.size.as_deref(), back.size()), (None, "cx22"), "empty goes back to the size Weft picks");
    assert_eq!(world.made_size(), "cx22");
    let unconnected = block_on(world.clouds().set_size(&world.cloud, CloudKind::Vultr, "vc2-4c-8gb"));
    assert_eq!(unconnected.unwrap_err(), CloudError::NotConnected("vultr"));
}

/// Two cx42 at €16.49 are €32.98 a month already, whatever size is picked for the next: a team that picked a smaller one
/// was told €13.53 at most, and went on paying for the two.
#[test]
fn the_most_an_account_costs_counts_the_servers_made_of_a_larger_size() {
    let world = world();
    let euros = |amount| MonthlyPrice::from_decimal(amount, "EUR");
    world.cloud.set_price(euros("16.49"));
    world.connect("fsn1", Some("cx42")).unwrap();
    assert_eq!([world.made_size(), world.made_size()], ["cx42", "cx42"]);
    world.cloud.set_price(euros("4.51"));
    block_on(world.clouds().set_size(&world.cloud, CloudKind::Hetzner, "")).unwrap();
    let most = || {
        let (account, kept) = block_on(world.clouds().accounts()).unwrap().remove(0);
        account.most_a_month(&kept, account.max_servers)
    };
    assert_eq!(most(), euros("37.49"), "the two, and one of cx22 its limit of 3 still allows");
    assert_eq!(world.made_size(), "cx22");
    assert_eq!(most(), euros("37.49"));
    block_on(world.clouds().set_limit(&world.cloud, CloudKind::Hetzner, "5")).unwrap();
    assert_eq!(most(), euros("46.51"));
}
