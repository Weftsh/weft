use std::sync::Arc;

use weft_adapter_fakes::{MemoryCertificates, MemoryResolver};

use super::*;

/// The fakes, shared with the checks so a test can change what they answer and see what was asked.
#[derive(Clone, Default)]
struct Shared {
    resolver: Arc<MemoryResolver>,
    probe: Arc<MemoryCertificates>,
}

impl Shared {
    fn checking(&self) -> DomainChecking {
        DomainChecking::new(Arc::clone(&self.resolver), Arc::clone(&self.probe), false)
    }
}

fn domain(text: &str) -> CustomDomain {
    CustomDomain::parse(text, &[]).unwrap()
}

fn reached(address: &str) -> BTreeSet<IpAddr> {
    BTreeSet::from([address.parse().unwrap()])
}

fn pointed_here(shared: &Shared, name: &str) {
    shared
        .resolver
        .answer(name, Resolved { aliases: vec!["shop.weft.sh".to_owned()], addresses: Vec::new() });
}

const AT: Timestamp = Timestamp::from_millis(1_000_000);

#[tokio::test]
async fn checks_every_domain_at_once_and_says_each_in_its_own_place() {
    let shared = Shared::default();
    pointed_here(&shared, "www.shop.com");
    shared.probe.serve("95.217.0.10".parse().unwrap(), &["www.shop.com"]);
    let checking = shared.checking();
    let domains = [domain("shop.com"), domain("www.shop.com"), domain("www.shop.example")];
    let statuses = checking.statuses(&domains, "shop.weft.sh", &reached("95.217.0.10"), AT, false).await;
    assert_eq!(statuses, [DomainStatus::Waiting, DomainStatus::Live, DomainStatus::Waiting]);
}

#[tokio::test]
async fn keeps_a_check_for_twenty_seconds_then_asks_again() {
    let shared = Shared::default();
    let checking = shared.checking();
    let domains = [domain("www.shop.com")];
    let here = reached("95.217.0.10");
    assert_eq!(checking.statuses(&domains, "shop.weft.sh", &here, AT, false).await, [DomainStatus::Waiting]);
    pointed_here(&shared, "www.shop.com");
    let soon = AT.plus(Duration::from_secs(19));
    assert_eq!(
        checking.statuses(&domains, "shop.weft.sh", &here, soon, false).await,
        [DomainStatus::Waiting]
    );
    assert_eq!(shared.resolver.asked().len(), 1, "a page drawn twice asks once");
    let later = AT.plus(KEPT_FOR);
    let checked = checking.statuses(&domains, "shop.weft.sh", &here, later, false).await;
    assert!(matches!(checked.as_slice(), [DomainStatus::Certificate { .. }]), "{checked:?}");
}

#[tokio::test]
async fn lets_go_of_the_checks_too_old_to_answer_with() {
    let checking = Shared::default().checking();
    let here = reached("95.217.0.10");
    let named: Vec<CustomDomain> = (0..50).map(|n| domain(&format!("made-up-{n}.example"))).collect();
    checking.statuses(&named, "shop.weft.sh", &here, AT, false).await;
    let held = || checking.kept.lock().unwrap().len();
    assert_eq!(held(), 50);
    checking.statuses(&[domain("shop.com")], "shop.weft.sh", &here, AT.plus(KEPT_FOR), false).await;
    assert_eq!(held(), 1, "one asked about lately, not every name anyone made up");
}

#[tokio::test]
async fn asks_again_when_asked_afresh_or_when_production_moves() {
    let shared = Shared::default();
    let checking = shared.checking();
    let domains = [domain("www.shop.com")];
    checking.statuses(&domains, "shop.weft.sh", &reached("95.217.0.10"), AT, false).await;
    checking.statuses(&domains, "shop.weft.sh", &reached("95.217.0.10"), AT, true).await;
    assert_eq!(shared.resolver.asked().len(), 2, "a domain just added is asked afresh");
    checking.statuses(&domains, "shop.weft.sh", &reached("95.217.0.11"), AT, false).await;
    assert_eq!(shared.resolver.asked().len(), 3, "production moved: what was kept was about where it was");
}
