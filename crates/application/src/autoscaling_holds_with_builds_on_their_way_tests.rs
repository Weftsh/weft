//! What a hold at the limit says of apps from folders while the team's bucket has not said that it holds their builds
//! (decisions 0071 and 0254; review of #1714): never that only one server has them, and never other than `clouds.list`.

use weft_domain::{ALERT_LEASE, EmailAddress, alert_mail};

use super::*;

const FROM_A_FOLDER: &str = "deployed from a folder";

impl World {
    /// One look in `bucket`, which holds at the limit: the reason in the activity log.
    fn holds_in(&self, team_has_one: Option<bool>, bucket: &Of) -> String {
        let autoscaling = Autoscaling { bucket: team_has_one, kept: bucket, ..self.autoscaling() };
        let mut looked = block_on(autoscaling.tick(|_| Some(&self.cloud), &test_release())).unwrap();
        let held = looked.wrote.pop().expect("it says that it holds");
        assert!(held.what.starts_with("held at the limit of 1 server in hetzner"), "{held:?}");
        assert!(block_on(self.servers.moving()).unwrap().is_empty());
        held.why
    }

    /// What `clouds.list` says of the one account of a team with a bucket. It asks the bucket nothing.
    fn listed_in(&self, bucket: &Of) -> Vec<String> {
        let autoscaling = Autoscaling { bucket: BUCKET, kept: bucket, ..self.autoscaling() };
        let accounts = block_on(autoscaling.cloud().accounts()).unwrap();
        block_on(autoscaling.stays(&accounts)).unwrap().into_values().flatten().collect()
    }
}

/// srv_own of 1024 MB is full with docs and shop, both from folders; the account's one server, of 4096 MB,
/// takes only productions and is empty; and a preview waits for a server.
fn held_with() -> (World, String) {
    let world = World::new(1024, "1", ScalingMode::On);
    let made = world.made_and_called_in(4096).id.to_string();
    for server in ["srv_own", &made] {
        let labels = weft_domain::ServerLabel::parse_set("prod").unwrap();
        assert!(block_on(world.servers.label(&world.team, &id(server), labels)).unwrap());
    }
    world.serving("docs", "srv_own", None);
    world.serving("shop", "srv_own", None);
    world.waiting_build_of(&world.team, "prj_waits", EnvTarget::Preview);
    (world, made)
}

#[test]
fn says_nothing_of_apps_whose_builds_the_bucket_may_get_as_the_list_does() {
    for bucket in only(&[]) {
        let (world, _) = held_with();
        world.confirm_an_address();
        let why = world.holds_in(BUCKET, &bucket);
        assert!(why.ends_with("; at the limit of 1 server"), "{bucket:?}: {why}");
        assert_eq!(world.listed_in(&bucket), Vec::<String>::new(), "{bucket:?}");
        let mailed = block_on(world.activity.claim_alerts(world.clock.now(), ALERT_LEASE, 10)).unwrap();
        let to = EmailAddress::parse("ops@example.com").unwrap();
        let mails: Vec<_> =
            mailed.iter().map(|alert| alert_mail(&alert.entry, &to, "https://cp.test").text).collect();
        assert!(mails.len() == 1 && mails[0].contains(&why), "{mails:?}");
        assert!(!mails[0].contains(FROM_A_FOLDER), "{mails:?}");
    }
}

/// Each of the apps rests, as moves of them were called off. Off a busy server they would go all the same, so there the look
/// asks the bucket of them first, and never whether they rest.
#[test]
fn says_that_apps_rest_as_the_list_does_whatever_the_bucket_said_of_them() {
    for (is_busy, bucket) in [false, true].into_iter().flat_map(|busy| only(&[]).map(|b| (busy, b))) {
        let (world, made) = held_with();
        for app in ["docs", "shop"] {
            let all = Of { apps: &["docs", "shop"], else_says: InBucket::NotYet };
            let autoscaling = Autoscaling { bucket: BUCKET, kept: &all, ..world.autoscaling() };
            let (from, to, production) = (id("srv_own"), id(&made), EnvTarget::Production);
            let moving = autoscaling.moving();
            let booked =
                block_on(moving.relieve(&from, &to, &prj(app), production, &autoscaling.builds(), ""))
                    .unwrap();
            let (booked, _) = booked.unwrap();
            let off =
                world.servers.advance(&booked.id, weft_domain::MoveEvent::Cancel, world.clock.now(), None);
            assert!(block_on(off).unwrap());
        }
        if is_busy {
            world.clock.advance(Duration::from_secs(45));
            world.calling("srv_own", 1024);
            world.calls_in(&made, 2);
            world.used(&prj("docs"), "srv_own", 60);
            world.used(&prj("shop"), "srv_own", 30);
        }
        let listed = world.listed_in(&bucket);
        assert_eq!(listed.len(), 2, "what is unused, and that the moves were cancelled: {listed:?}");
        let why = world.holds_in(BUCKET, &bucket);
        assert!(
            why.ends_with(&format!("; at the limit of 1 server. {}", listed.join(" "))),
            "busy: {is_busy}, {bucket:?}: {why}"
        );
    }
}

/// What keeps an app whatever the bucket holds is said still.
#[test]
fn says_the_domain_that_keeps_an_app_from_a_folder_as_the_list_does() {
    for bucket in only(&[]) {
        let (world, _) = held_with();
        for (project, domain) in [("docs", "docs.example"), ("shop", "shop.example")] {
            let domain = weft_domain::CustomDomain::parse(domain, &[]).unwrap();
            block_on(weft_ports::DomainStore::add(&world.domains, &prj(project), &domain)).unwrap();
        }
        let listed = world.listed_in(&bucket);
        assert!(listed[1].contains("because docs.example points at"), "{listed:?}");
        let why = world.holds_in(BUCKET, &bucket);
        assert!(why.ends_with(&listed.join(" ")) && !why.contains(FROM_A_FOLDER), "{bucket:?}: {why}");
    }
}

/// Whether the team has a bucket could not be read: the list fails then, and the hold does not guess that it has none.
#[test]
fn says_that_only_one_server_has_a_build_only_where_the_team_is_known_to_have_no_bucket() {
    let bucket = Of { apps: &[], else_says: InBucket::Unknown };
    let (world, _) = held_with();
    let why = world.holds_in(UNREAD, &bucket);
    assert!(why.ends_with("; at the limit of 1 server"), "{why}");
    let (world, _) = held_with();
    let why = world.holds_in(NO_BUCKET, &bucket);
    assert!(why.contains(FROM_A_FOLDER), "{why}");
}
