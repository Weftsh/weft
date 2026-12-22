//! What becomes of a team's edge and the entry that tells of it are written in one step (`TellsOfEdges`): where the entry
//! cannot be written nothing changes, and whoever comes next makes the change and tells it.

use super::*;

impl World {
    /// Everything the edge's entries say, oldest first.
    fn said(&self) -> Vec<String> {
        let mut entries = block_on(self.activity.recent_by(&self.team, EDGE, 20)).unwrap();
        entries.reverse();
        entries.into_iter().map(|entry| entry.what).collect()
    }
}

fn untold<T: std::fmt::Debug>(outcome: &Result<T, EdgeError>) {
    assert!(matches!(outcome, Err(EdgeError::Unavailable(_))), "{outcome:?}");
}

#[test]
fn is_turned_on_with_its_entry_or_not_at_all() {
    let world = World::new(&[8192, 4096]);
    world.activity.fail_next_word();
    untold(&world.enable());
    assert_eq!(block_on(world.edge().get()).unwrap(), None, "no name is pointed at it");
    assert!(world.said().is_empty());
    let edge = world.enable().unwrap();
    let [on] = &world.said()[..] else { panic!("one entry") };
    assert!(on.starts_with(&format!("edge mode is on: every app answers at {}", edge.address)), "{on}");
    // The provider made an address for the one that did not come on, and the next look gives it back.
    let asked = block_on(world.servers.addresses_asked()).unwrap();
    let [left] = asked.as_slice() else { panic!("one address asked for and held by no edge: {asked:?}") };
    world.clock.advance(left.settles_in(world.clock.now()));
    block_on(world.edge().settle(&world.cloud, left)).unwrap();
    let billed: Vec<String> = world.cloud.addresses().into_iter().map(|address| address.id).collect();
    assert_eq!(billed, [edge.address_id], "only the edge's is billed");
}

#[test]
fn is_turned_off_with_its_entry_or_not_at_all() {
    let world = World::new(&[8192, 4096]);
    let edge = world.enable().unwrap();
    world.activity.fail_next_word();
    untold(&block_on(world.edge().disable()));
    assert_eq!(block_on(world.edge().get()).unwrap(), Some(edge.clone()), "on, as it was");
    block_on(world.edge().disable()).unwrap();
    assert_eq!(world.said()[1..], [turned_off(edge.address).0], "told once");
}

#[test]
fn passes_to_another_server_with_its_entry_or_not_at_all() {
    let world = World::new(&[8192, 4096]);
    let address = world.enable().unwrap().address;
    let (one, two) = (world.id(0), world.id(1));
    world.clock.advance(Duration::from_secs(120));
    world.call_in(&two, 4096, true);
    world.activity.fail_next_word();
    untold(&block_on(world.edge().choose_servers()));
    assert_eq!(world.pair(), (Some(one.clone()), Some(two.clone())), "as it was");
    let told = world.pass();
    assert_eq!(world.pair(), (Some(two.clone()), None));
    let what = format!("{two} took the edge address {address} from {one}: {one} went offline");
    assert_eq!(told.iter().map(|entry| entry.what.as_str()).collect::<Vec<_>>(), [what.as_str()]);
    assert_eq!(world.said()[1..], [what], "told once");
}
