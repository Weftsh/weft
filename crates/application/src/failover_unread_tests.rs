//! A failed server that a row this release cannot read still holds, as a later one leaves behind when an operator goes
//! back: no list names the row, so the store says which servers have one and ends it.

use super::*;

impl World {
    fn unread_on(&self, id: &str) -> bool {
        !block_on(self.servers.unread_on(&[server(id)])).unwrap().is_empty()
    }
}

#[test]
fn reaches_a_failed_server_that_only_a_row_nobody_can_read_holds() {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.calls("srv_b", Some("198.51.100.2"));
    world.servers.left_unread(&server("srv_b"));
    world.later(29, &[("srv_a", Some("203.0.113.1"))]);
    assert!(world.pass().is_empty(), "srv_b is not quiet for long enough");
    assert!(world.unread_on("srv_b"));

    world.later(2, &[("srv_a", Some("203.0.113.1"))]);
    world.routers.answering.lock().unwrap().insert("http://198.51.100.2/".to_owned());
    assert!(world.pass().is_empty(), "srv_b's router answers: it is cut off, not failed");
    assert!(world.unread_on("srv_b"));

    world.routers.answering.lock().unwrap().clear();
    let passed = world.pass();
    assert_eq!((passed.len(), passed[0].server.as_str(), &passed[0].unfinished), (1, "srv_b", &None));
    assert!(!world.unread_on("srv_b"));
    assert!(world.told().is_empty(), "nobody has words for it");
    assert!(world.pass().is_empty(), "srv_b holds nothing now");
}

#[test]
fn leaves_what_nobody_can_read_on_a_server_that_calls() {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.calls("srv_b", Some("198.51.100.2"));
    world.runs("shop", EnvTarget::Production, "srv_b");
    world.servers.left_unread(&server("srv_a"));
    world.servers.left_unread(&server("srv_b"));
    world.later(31, &[("srv_a", Some("203.0.113.1"))]);
    let passed = world.pass();
    assert_eq!((passed.len(), passed[0].moved.len()), (1, 1), "{passed:?}");
    assert_eq!((world.unread_on("srv_a"), world.unread_on("srv_b")), (true, false));
}
