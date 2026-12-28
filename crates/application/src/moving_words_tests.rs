//! What a drain leaves a person to do by hand as it books each production: point each custom domain that reaches it
//! by an address at the server it moves to (decision 0071), said in the activity log for every app it books, not
//! only the first, whose move the drain's own answer describes.

use weft_domain::CustomDomain;
use weft_ports::DomainStore;

use super::*;

impl World {
    /// `id` calls in again, saying its public address.
    fn at(&self, id: &str, memory_mb: u64, address: &str) {
        let mut report = AgentReport::new("0.1.0", Some(memory_mb));
        report.address = Some(address.parse().unwrap());
        block_on(self.servers.seen(&server(id), &self.team, &report, self.clock.now())).unwrap();
    }

    fn reaches(&self, project: &str, domain: &str) {
        let domain = CustomDomain::parse(domain, &[]).unwrap();
        block_on(self.domains.add(&ProjectId::parse(project).unwrap(), &domain)).unwrap();
    }
}

#[test]
fn a_drain_says_which_record_to_change_for_each_production_it_books_that_a_domain_reaches_by_address() {
    let world = pool();
    world.at("srv_2", 4096, "198.51.100.2");
    world.reaches("shop", "shop.example");
    world.reaches("shop", "www.shop.example");
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        assert!(world.report(from, &docs, step));
    }
    world.step();
    let log = world.log();
    assert_eq!(
        log.first().unwrap(),
        "octocat: moving docs's production from srv_1 to srv_2 (srv_1 is draining)"
    );
    assert_eq!(
        log.last().unwrap(),
        "drain: moving shop's production from srv_1 to srv_2 (srv_1 is draining; point shop.example's A record at \
         srv_2's address, 198.51.100.2; point www.shop.example's A record at srv_2's address, 198.51.100.2)"
    );
}

#[test]
fn a_drain_says_a_record_is_to_change_before_the_server_it_books_onto_has_said_its_address() {
    let world = World::new();
    world.connected("srv_1", 2048);
    world.at("srv_2", 4096, "2001:db8::2");
    world.connected("srv_3", 1024);
    world.runs("shop", "srv_1");
    world.runs("blog", "srv_1");
    world.reaches("shop", "shop.example");
    world.reaches("blog", "blog.example");
    world.drain("srv_1").unwrap();
    let log = world.log();
    let said = log.last().unwrap();
    assert!(
        said.contains(".example's AAAA record at srv_2's address, 2001:db8::2)"),
        "an IPv6 address: {said}"
    );
    let quiet = World::new();
    quiet.connected("srv_1", 2048);
    quiet.connected("srv_2", 4096);
    quiet.runs("shop", "srv_1");
    quiet.reaches("shop", "shop.example");
    quiet.drain("srv_1").unwrap();
    assert_eq!(
        quiet.log().last().unwrap(),
        "octocat: moving shop's production from srv_1 to srv_2 (srv_1 is draining; point shop.example's A record at \
         srv_2's address, which its agent has not said yet)"
    );
}

/// `StepToldMC.must-fail-split.cfg`: a move booked first and told of after it would send docs on its way with nobody told
/// which record to change.
#[test]
fn a_drain_books_its_next_move_only_once_the_log_can_say_so() {
    let world = pool();
    world.at("srv_2", 4096, "198.51.100.2");
    world.reaches("docs", "docs.example");
    let (is, to) = (Standing::Active, Standing::Draining);
    assert!(block_on(world.servers.stand(&server("srv_1"), is, to, false)).unwrap());
    world.activity.refuse_for(&world.team);
    for _ in 0..2 {
        let turn = block_on(world.moving().step(true, &world.builds()));
        assert!(matches!(turn, Err(MoveError::Unavailable(_))), "{turn:?}");
        assert_eq!(block_on(world.servers.moving()).unwrap(), []);
        assert_eq!((world.standing("srv_1"), world.log()), (Standing::Draining, vec![]));
    }
    world.activity.refuse_for(&TeamId::parse("team_other").unwrap());
    assert!(world.step(), "the next turn books it");
    let moving = block_on(world.servers.moving()).unwrap();
    assert_eq!(moving.iter().map(|m| m.project.as_str()).collect::<Vec<_>>(), ["docs"]);
    assert!(!world.step());
    assert_eq!(
        world.log(),
        [
            "drain: moving docs's production from srv_1 to srv_2 (srv_1 is draining; point docs.example's A record at \
          srv_2's address, 198.51.100.2)"
        ],
        "told once"
    );
}
