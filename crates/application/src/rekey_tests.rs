use std::sync::Arc;

use weft_adapter_fakes::{ManualClock, MemoryClouds, MemoryEnv, TestSealer};
use weft_domain::{
    BucketPlace, CloudAccount, CloudKind, EnvName, EnvTarget, MonthlyPrice, ProjectId, ScalingMode, ServerId,
    TeamId, Timestamp, WebhookEndpointId,
};
use weft_ports::{CloudStore, EnvStore, StoredEnv};
use weft_testkit::block_on;

use super::*;
use crate::env_vars::{EnvVarError, EnvVars};
use crate::key_ring::Keyed;

fn sealer(key: &str) -> Keyed<dyn Sealer> {
    Keyed::new(KeyId::parse(key).unwrap(), Arc::new(TestSealer::under(key)))
}

fn switched() -> KeyRing<dyn Sealer> {
    KeyRing::switched(sealer("new"), sealer("old"))
}

fn shop() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

fn vars<'a, X: Sealer + ?Sized>(
    store: &'a MemoryEnv,
    sealer: &'a X,
    clock: &'a ManualClock,
) -> EnvVars<'a, MemoryEnv, X, ManualClock> {
    EnvVars { store, sealer, clock }
}

fn sealed_bytes(store: &MemoryEnv) -> Vec<Vec<u8>> {
    block_on(store.list(&shop())).unwrap().into_iter().map(|stored| stored.sealed).collect()
}

#[test]
fn a_switched_control_plane_seals_every_variable_again_and_each_still_opens() {
    let (store, clock, old) = (MemoryEnv::default(), ManualClock::at(7), TestSealer::under("old"));
    for (name, value) in [("DATABASE_URL", "postgres://db"), ("API_KEY", "k-1")] {
        block_on(vars(&store, &old, &clock).set(&shop(), name, value, "", false)).unwrap();
    }
    // Empty plaintext can already be sealed (historical); set refuses a new empty value (decision 0200).
    for target in [EnvTarget::Production, EnvTarget::Preview] {
        let stored = StoredEnv {
            name: EnvName::parse("EMPTY").unwrap(),
            target,
            sealed: old.seal("", "prj_shop/EMPTY"),
            write_only: false,
            service: None,
            updated_at: Timestamp::from_millis(7),
        };
        block_on(store.set(&shop(), stored)).unwrap();
    }
    let ring = switched();
    let rekey = Rekey { values: &store, ring: &ring };
    assert_eq!(
        block_on(rekey.tally(SealedKind::Variables)).unwrap(),
        Tally { kept: 0, leaving: 6, unopenable: 0 }
    );

    let pass = block_on(rekey.pass(SealedKind::Variables)).unwrap();
    assert_eq!(pass, Pass { resealed: 6, changed: 0, unopenable: 0 });
    assert_eq!(
        block_on(rekey.tally(SealedKind::Variables)).unwrap(),
        Tally { kept: 6, leaving: 0, unopenable: 0 }
    );
    assert_eq!(block_on(rekey.pass(SealedKind::Variables)).unwrap(), Pass::default(), "nothing left to do");

    let ended = KeyRing::settled(sealer("new"));
    let values = block_on(vars(&store, &ended, &clock).values(&shop(), EnvTarget::Production)).unwrap();
    assert_eq!((values["DATABASE_URL"].as_str(), values["API_KEY"].as_str()), ("postgres://db", "k-1"));
    assert!(matches!(
        block_on(vars(&store, &old, &clock).values(&shop(), EnvTarget::Preview)),
        Err(EnvVarError::Unreadable(_))
    ));
}

#[test]
fn seals_nothing_again_before_the_switch_and_counts_what_is_under_the_key_that_goes() {
    let (store, clock, old) = (MemoryEnv::default(), ManualClock::at(7), TestSealer::under("old"));
    block_on(vars(&store, &old, &clock).set(&shop(), "API_KEY", "k-1", "production", false)).unwrap();
    let before = sealed_bytes(&store);
    for ring in [KeyRing::accepting(sealer("old"), sealer("new")), KeyRing::settled(sealer("old"))] {
        let rekey = Rekey { values: &store, ring: &ring };
        assert_eq!(block_on(rekey.pass(SealedKind::Variables)).unwrap(), Pass::default(), "{ring:?}");
        assert_eq!(sealed_bytes(&store), before, "{ring:?}");
    }
    let accepting = KeyRing::accepting(sealer("old"), sealer("new"));
    let tally = block_on(Rekey { values: &store, ring: &accepting }.tally(SealedKind::Variables)).unwrap();
    assert_eq!(tally, Tally { kept: 0, leaving: 1, unopenable: 0 }, "its own key is the one that goes");
    let settled = KeyRing::settled(sealer("old"));
    let tally = block_on(Rekey { values: &store, ring: &settled }.tally(SealedKind::Variables)).unwrap();
    assert_eq!(tally, Tally { kept: 1, leaving: 0, unopenable: 0 });
}

#[test]
fn leaves_a_value_under_a_key_it_does_not_hold_as_it_is_and_counts_it() {
    let (store, clock) = (MemoryEnv::default(), ManualClock::at(7));
    block_on(vars(&store, &TestSealer::under("stranger"), &clock).set(
        &shop(),
        "API_KEY",
        "k-1",
        "preview",
        false,
    ))
    .unwrap();
    let before = sealed_bytes(&store);
    let ring = switched();
    let rekey = Rekey { values: &store, ring: &ring };
    assert_eq!(
        block_on(rekey.tally(SealedKind::Variables)).unwrap(),
        Tally { kept: 0, leaving: 0, unopenable: 1 }
    );
    assert_eq!(
        block_on(rekey.pass(SealedKind::Variables)).unwrap(),
        Pass { resealed: 0, changed: 0, unopenable: 1 }
    );
    assert_eq!(sealed_bytes(&store), before);
}

#[test]
fn a_value_moved_to_another_project_opens_under_no_key() {
    let (store, old) = (MemoryEnv::default(), TestSealer::under("old"));
    let stolen = old.seal("k-1", "prj_other/API_KEY");
    let stored = StoredEnv {
        name: EnvName::parse("API_KEY").unwrap(),
        target: EnvTarget::Production,
        sealed: stolen,
        write_only: false,
        service: None,
        updated_at: Timestamp::from_millis(7),
    };
    block_on(store.set(&shop(), stored)).unwrap();
    let ring = switched();
    let rekey = Rekey { values: &store, ring: &ring };
    assert_eq!(block_on(rekey.pass(SealedKind::Variables)).unwrap().unopenable, 1);
}

#[test]
fn reads_every_page() {
    let (store, old) = (MemoryEnv::default(), TestSealer::under("old"));
    for n in 0..(PAGE * 2 + 7) {
        let name = format!("KEY_{n}");
        let stored = StoredEnv {
            name: EnvName::parse(&name).unwrap(),
            target: EnvTarget::Preview,
            sealed: old.seal("value", &format!("prj_shop/{name}")),
            write_only: false,
            service: None,
            updated_at: Timestamp::from_millis(7),
        };
        block_on(store.set(&shop(), stored)).unwrap();
    }
    let ring = switched();
    let rekey = Rekey { values: &store, ring: &ring };
    assert_eq!(block_on(rekey.pass(SealedKind::Variables)).unwrap().resealed, PAGE * 2 + 7);
    assert_eq!(block_on(rekey.tally(SealedKind::Variables)).unwrap().kept, PAGE * 2 + 7);
}

/// A store in which a person sets the variable again just as the pass writes it back.
struct SetMeanwhile<'a> {
    store: &'a MemoryEnv,
    clock: ManualClock,
}

impl SealedValues for SetMeanwhile<'_> {
    async fn sealed(
        &self,
        kind: SealedKind,
        after: Option<&SealedAt>,
        limit: usize,
    ) -> Result<Vec<SealedValue>, SealedStoreError> {
        self.store.sealed(kind, after, limit).await
    }

    async fn reseal(&self, value: &SealedValue, now: &[u8]) -> Result<bool, SealedStoreError> {
        let ring = switched();
        vars(self.store, &ring, &self.clock)
            .set(&shop(), "API_KEY", "k-2", "production", false)
            .await
            .unwrap();
        self.store.reseal(value, now).await
    }
}

#[test]
fn keeps_a_change_a_person_made_while_the_pass_ran() {
    let (store, clock, old) = (MemoryEnv::default(), ManualClock::at(7), TestSealer::under("old"));
    block_on(vars(&store, &old, &clock).set(&shop(), "API_KEY", "k-1", "production", false)).unwrap();
    let ring = switched();
    let racing = SetMeanwhile { store: &store, clock: ManualClock::at(8) };
    let pass = block_on(Rekey { values: &racing, ring: &ring }.pass(SealedKind::Variables)).unwrap();
    assert_eq!(pass, Pass { resealed: 0, changed: 1, unopenable: 0 });
    let values = block_on(vars(&store, &ring, &clock).values(&shop(), EnvTarget::Production)).unwrap();
    assert_eq!(values["API_KEY"], "k-2", "the person's value, not the pass's");
}

#[test]
fn moves_a_first_team_cloud_token_from_where_tokens_were_sealed_before_teams() {
    let (store, old) = (MemoryClouds::default(), TestSealer::under("old"));
    let first = TeamId::first();
    let account = |sealed_token: Vec<u8>| CloudAccount {
        team: first.clone(),
        kind: CloudKind::Hetzner,
        region: "fsn1".to_owned(),
        max_servers: 3,
        scaling: ScalingMode::On,
        sealed_token,
        created_at: Timestamp::from_millis(5),
        price: MonthlyPrice::from_decimal("4.51", "EUR"),
        size: None,
    };
    block_on(store.connect(account(old.seal("hcloud-token", "cloud-token/hetzner")))).unwrap();
    let ring = switched();
    let rekey = Rekey { values: &store, ring: &ring };
    assert_eq!(block_on(rekey.tally(SealedKind::CloudTokens)).unwrap().leaving, 1);
    assert_eq!(block_on(rekey.pass(SealedKind::CloudTokens)).unwrap().resealed, 1);
    let kept = block_on(store.accounts(&first)).unwrap().remove(0).sealed_token;
    let now = crate::clouds::token_context(&first, CloudKind::Hetzner);
    assert_eq!(
        TestSealer::under("new").open(&kept, &now).unwrap(),
        "hcloud-token",
        "bound where tokens are now"
    );
}

#[test]
fn binds_each_kind_where_its_use_case_seals_it() {
    let team = TeamId::parse("team_a").unwrap();
    let other = TeamId::parse("team_b").unwrap();
    let cloud =
        |team: &TeamId| Bound::of(&SealedAt::CloudToken { team: team.clone(), kind: CloudKind::Vultr });
    assert_eq!(cloud(&team).before, None, "only the first team's tokens were sealed before teams");
    assert_ne!(cloud(&team).now, cloud(&other).now);
    assert_eq!(cloud(&TeamId::first()).before.as_deref(), Some("cloud-token/vultr"));
    let answer = Bound::of(&SealedAt::Answer { scope: "team_a".to_owned(), key: "k".to_owned() });
    assert_eq!(answer.now, crate::idempotency::context("team_a", "k"));
    let server = ServerId::parse("srv_a").unwrap();
    let ssh = Bound::of(&SealedAt::SshKey { server: server.clone() });
    assert_eq!(ssh, Bound { now: crate::connect::ssh_key_context(&server), before: None });
    let place = BucketPlace::parse("https://s3.example.com", "eu-1", "assets", Some("weft")).unwrap();
    let at = SealedAt::BucketSecret { team: team.clone(), place: place.clone(), access_key: "AK".to_owned() };
    assert_eq!(Bound::of(&at).now, crate::storage::secret_context(&team, &place, "AK"));
    let endpoint = WebhookEndpointId::parse("whook_1").unwrap();
    let hook = SealedAt::WebhookSecret { team: team.clone(), endpoint: endpoint.as_str().to_owned() };
    assert_eq!(Bound::of(&hook).now, crate::webhooks::secret_context(&team, &endpoint));
    assert_eq!(Bound::of(&hook).before, None);
    let corrupt = SealedAt::WebhookSecret { team, endpoint: "NOT AN ID".to_owned() };
    assert_eq!(Bound::of(&corrupt).now, "team/team_a/webhook/NOT AN ID");
}

#[test]
fn says_which_keys_it_holds_and_nothing_of_them() {
    let (store, ring) = (MemoryEnv::default(), switched());
    let shown = format!("{:?}", Rekey { values: &store, ring: &ring });
    assert!(shown.contains("\"new\"") && shown.contains("\"old\""), "{shown}");
}
