//! What a cloud account is said to cost a month at most, against what its servers are billed: a team that picked a
//! smaller size read less than it already paid, as its larger servers were counted at the smaller one's price.

use proptest::prelude::*;

use super::*;

fn euros(cents: u64) -> MonthlyPrice {
    MonthlyPrice { cents, currency: "EUR".to_owned() }
}

fn account(max_servers: u32, cents: u64) -> CloudAccount {
    CloudAccount {
        team: TeamId::first(),
        kind: CloudKind::Hetzner,
        region: "fsn1".to_owned(),
        max_servers,
        scaling: ScalingMode::On,
        sealed_token: Vec::new(),
        created_at: Timestamp::from_millis(0),
        price: Some(euros(cents)),
        size: None,
    }
}

/// A server made in `account` as it stands.
fn made(account: &CloudAccount, n: usize) -> CloudServer {
    CloudServer {
        id: ServerId::parse(&format!("srv_{n}")).unwrap(),
        team: account.team.clone(),
        kind: account.kind,
        machine: None,
        region: account.region.clone(),
        created_at: Timestamp::from_millis(0),
        size: Some(account.size().to_owned()),
        price: account.price.clone(),
    }
}

/// `account` once `size` is picked for the servers made from now on, one of which costs `cents`.
fn picking(account: CloudAccount, size: &str, cents: u64) -> CloudAccount {
    CloudAccount { size: Some(size.to_owned()), price: Some(euros(cents)), ..account }
}

#[test]
fn counts_a_server_at_the_price_of_the_size_it_was_made_of() {
    let before = picking(account(3, 451), "cx42", 1_602);
    let kept = [made(&before, 1), made(&before, 2)];
    let smaller = picking(before, "cx22", 451);
    let words = |limit| smaller.most_a_month(&kept, limit).map(|most| most.words());
    assert_eq!(words(3).as_deref(), Some("€36.55"), "two at €16.02 are billed, whatever the next would cost");
    assert_eq!(words(5).as_deref(), Some("€45.57"));
    assert_eq!(smaller.most_a_month(&[], 3), Some(euros(1_353)), "no server yet");
}

#[test]
fn counts_a_server_of_the_same_size_at_the_higher_of_its_price_then_and_now() {
    let kept = [made(&account(3, 451), 1)];
    let words = |account: CloudAccount| account.most_a_month(&kept, 1).map(|most| most.words());
    assert_eq!(words(account(1, 551)).as_deref(), Some("€5.51"), "a price raised may be raised for it too");
    assert_eq!(words(account(1, 351)).as_deref(), Some("€4.51"));
    assert_eq!(words(picking(account(1, 0), "cx42", 1_602)).as_deref(), Some("€4.51"), "a size it is not");
}

#[test]
fn does_not_know_the_most_where_a_price_is_not_said() {
    let priced = account(3, 451);
    let unsaid = CloudServer { price: None, ..made(&priced, 1) };
    let most =
        |account: &CloudAccount, kept: &CloudServer| account.most_a_month(std::slice::from_ref(kept), 3);
    assert_eq!(most(&priced, &unsaid), Some(euros(1_353)), "one of the same size costs what one costs now");
    let before = CloudServer { size: None, ..unsaid.clone() };
    assert_eq!(most(&priced, &before), Some(euros(1_353)), "and one kept before sizes were is taken for one");
    let larger = picking(priced.clone(), "cx42", 1_602);
    assert_eq!(most(&larger, &unsaid), None, "nobody said what a cx22 costs");
    assert_eq!(most(&CloudAccount { price: None, ..priced.clone() }, &unsaid), None);
    let dollars = CloudAccount { price: MonthlyPrice::from_decimal("24", "USD"), ..priced.clone() };
    assert_eq!(most(&dollars, &made(&priced, 1)), None, "two currencies have no sum");
}

#[derive(Debug, Clone)]
enum Change {
    /// Another size is picked, and one costs this.
    Size(u8, u64),
    /// The price is read again: the provider's own may have changed.
    Price(u64),
    Limit(u32),
    Create,
    /// One of those kept is removed.
    Remove(usize),
}

fn change() -> impl Strategy<Value = Change> {
    let cents = 1..100_000_u64;
    prop_oneof![
        (0..3_u8, cents.clone()).prop_map(|(size, cents)| Change::Size(size, cents)),
        cents.prop_map(Change::Price),
        (1..=LARGEST_LIMIT).prop_map(Change::Limit),
        Just(Change::Create),
        any::<usize>().prop_map(Change::Remove),
    ]
}

proptest! {
    /// Whatever is changed and in whatever order, a person is never told that less is billed at most than is billed now,
    /// and one more server allowed is one more at the price of now.
    #[test]
    fn the_most_is_never_less_than_the_servers_kept_cost(changes in prop::collection::vec(change(), 0..40)) {
        let mut account = account(3, 451);
        let mut kept: Vec<CloudServer> = Vec::new();
        for (n, change) in changes.into_iter().enumerate() {
            let room = kept.len() < account.max_servers as usize;
            match change {
                Change::Size(size, cents) => account = picking(account, &format!("cx{size}"), cents),
                Change::Price(cents) => account.price = Some(euros(cents)),
                Change::Limit(limit) if kept.len() <= limit as usize => account.max_servers = limit,
                Change::Create if room => kept.push(made(&account, n)),
                Change::Remove(which) if !kept.is_empty() => drop(kept.remove(which % kept.len())),
                _ => {}
            }
            let billed: u64 = kept.iter().filter_map(|server| Some(server.price.as_ref()?.cents)).sum();
            let most = |limit| account.most_a_month(&kept, limit).unwrap().cents;
            let (at_most, limit) = (most(account.max_servers), account.max_servers);
            prop_assert!(at_most >= billed, "{at_most} at most, and {billed} billed already");
            prop_assert_eq!(most(limit + 1) - at_most, account.price.as_ref().unwrap().cents);
        }
    }
}
