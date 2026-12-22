//! What becomes of a server whose provider's answer was lost: a machine Weft forgets is one its owner is billed for
//! and Weft never removes.

use weft_adapter_fakes::MemoryServers;
use weft_domain::AgentReport;
use weft_ports::ServerStore;

use super::*;

impl World {
    /// A machine Hetzner made whose answer was lost, and Weft's name for it there.
    fn lost(&self) -> String {
        self.connect("2").unwrap();
        self.cloud.lose_next_answer();
        block_on(self.clouds().create_server(&self.cloud, CloudKind::Hetzner, &test_release(), None))
            .unwrap_err();
        self.clock.advance(weft_domain::RESERVATION_SETTLES);
        block_on(self.cloud.list("provider-token", "weft")).unwrap().remove(0).name
    }

    fn settle(&self, records: &[ServerRecord]) -> Vec<String> {
        let rows = block_on(self.store.servers(&self.team)).unwrap();
        block_on(self.clouds().settle(&self.cloud, CloudKind::Hetzner, &rows, records)).unwrap()
    }
}

/// A list read a page at a time misses a server when another is removed between two pages.
#[test]
fn asks_again_before_it_frees_the_place_of_a_server_a_list_left_out() {
    let world = world();
    let name = world.lost();
    world.cloud.leave_out_of_lists(&name, 1);
    let done = world.settle(&[]);
    assert!(done.len() == 1 && done[0].starts_with("found srv_"), "{done:?}: the machine is billed for");
}

#[test]
fn never_frees_the_place_of_a_server_whose_agent_has_called_in() {
    let world = world();
    let name = world.lost();
    world.cloud.leave_out_of_lists(&name, 4);
    let kept = block_on(world.store.servers(&world.team)).unwrap();
    let servers = MemoryServers::default();
    let report = AgentReport::new("0.1.0", Some(4096));
    block_on(servers.seen(&kept[0].id, &world.team, &report, world.clock.now())).unwrap();
    let records = block_on(servers.list(&world.team)).unwrap();
    assert_eq!(world.settle(&records), Vec::<String>::new(), "it calls in, so its machine is there");
    assert_eq!(block_on(world.store.servers(&world.team)).unwrap(), kept, "kept, and billed for a reason");
    world.cloud.leave_out_of_lists(&name, 0);
    assert!(world.settle(&records)[0].starts_with("found srv_"), "and found once a list has it");
}
