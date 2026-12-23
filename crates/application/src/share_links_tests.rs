use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryShareLinks, SequentialIds};
use weft_domain::Revocation;
use weft_testkit::block_on;

use super::*;

const DAY: Duration = Duration::from_secs(24 * 3600);

fn shop() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

#[test]
fn keeps_each_link_it_makes_and_lists_it_until_it_runs_out() {
    let (store, ids, clock) = (MemoryShareLinks::default(), SequentialIds::default(), ManualClock::at(1_000));
    let links = ShareLinks { store: &store, ids: &ids, clock: &clock };
    let three = block_on(links.make(&shop(), "feature/login", "octocat", 3 * DAY)).unwrap();
    clock.advance(Duration::from_secs(1));
    let five = block_on(links.make(&shop(), "main", "the operator's token", 5 * DAY)).unwrap();
    assert_eq!((three.id.as_str(), three.made_by.as_str()), ("shl_1", "octocat"));
    assert_eq!(three.expires_at.as_millis(), 1_000 + 3 * 86_400_000);
    assert_eq!(three.revoked, None);
    assert_eq!(block_on(links.list(&shop())).unwrap(), vec![five.clone(), three]);
    clock.advance(4 * DAY);
    assert_eq!(block_on(links.list(&shop())).unwrap(), vec![five]);
}

#[test]
fn says_whether_a_revocation_stopped_the_link_and_keeps_the_first() {
    let (store, ids, clock) = (MemoryShareLinks::default(), SequentialIds::default(), ManualClock::at(1_000));
    let links = ShareLinks { store: &store, ids: &ids, clock: &clock };
    let made = block_on(links.make(&shop(), "main", "octocat", DAY)).unwrap();
    let first = block_on(links.revoke(&shop(), &made.id, "octocat")).unwrap().unwrap();
    assert!(first.now);
    let kept = Revocation { by: "octocat".to_owned(), at: clock.now() };
    assert_eq!(first.link.revoked, Some(kept.clone()));
    clock.advance(Duration::from_secs(5));
    let again = block_on(links.revoke(&shop(), &made.id, "hubot")).unwrap().unwrap();
    assert!(!again.now);
    assert_eq!(again.link.revoked, Some(kept));
    let blog = ProjectId::parse("prj_blog").unwrap();
    assert_eq!(block_on(links.revoke(&blog, &made.id, "octocat")).unwrap(), None);
    assert_eq!(block_on(links.revoke(&shop(), "shl_99", "octocat")).unwrap(), None);
}

#[test]
fn names_a_revoked_link_until_a_day_after_it_runs_out() {
    let (store, ids, clock) = (MemoryShareLinks::default(), SequentialIds::default(), ManualClock::at(1_000));
    let links = ShareLinks { store: &store, ids: &ids, clock: &clock };
    let revoked = block_on(links.make(&shop(), "main", "octocat", DAY)).unwrap();
    block_on(links.make(&shop(), "main", "octocat", DAY)).unwrap();
    block_on(links.revoke(&shop(), &revoked.id, "octocat")).unwrap();
    let named = vec![(shop(), revoked.id)];
    assert_eq!(block_on(links.named_revoked(&[shop()])).unwrap(), named);
    clock.advance(DAY + REVOKED_NAMED_FOR - Duration::from_millis(1));
    assert_eq!(block_on(links.named_revoked(&[shop()])).unwrap(), named);
    clock.advance(Duration::from_millis(1));
    assert_eq!(block_on(links.named_revoked(&[shop()])).unwrap(), Vec::new());
}

#[test]
fn a_full_project_is_told_when_its_next_link_can_be_made_and_makes_it_then() {
    let (store, ids, clock) = (MemoryShareLinks::default(), SequentialIds::default(), ManualClock::at(1_000));
    let links = ShareLinks { store: &store, ids: &ids, clock: &clock };
    let make = |days: u32| block_on(links.make(&shop(), "main", "octocat", days * DAY));
    for _ in 2..MAX_SHARE_LINKS {
        make(30).unwrap();
    }
    let (soon, later) = (make(2).unwrap(), make(5).unwrap());
    block_on(links.revoke(&shop(), &later.id, "octocat")).unwrap();
    let when = soon.expires_at.plus(REVOKED_NAMED_FOR);
    let refused = make(1).unwrap_err().to_string();
    assert!(refused.contains(&format!("the next can be made from {}", when.to_the_minute())), "{refused}");
    clock.advance(when.since(clock.now()) - Duration::from_millis(1));
    make(1).unwrap_err();
    clock.advance(Duration::from_millis(1));
    make(1).unwrap();
}
