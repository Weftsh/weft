//! Scenarios run side by side, and each takes ports on the same loopback addresses.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};

use super::{PLACES, Places};
use crate::steps::{builds, crossing, projects, spreads};
use crate::world::Weft;

fn address(n: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(127, 0, 0, n))
}

/// `port` as another scenario takes it at every address of a scenario's servers: the listeners it was given.
fn taken_by_another(port: u16) -> Vec<TcpListener> {
    (1..=PLACES).filter_map(|n| TcpListener::bind((address(n), port)).ok()).collect()
}

async fn a_control_plane() -> Weft {
    let mut world = Weft::default();
    projects::start_control_plane(&mut world, false, false).await;
    world
}

#[tokio::test]
async fn a_port_picked_is_nobody_elses_at_any_address_until_a_router_listens_there() {
    let mut places = Places::held();
    let port = places.0[0].1.local_addr().unwrap().port();
    assert!(taken_by_another(port).is_empty(), "another scenario took {port}");
    for n in 1..=PLACES {
        let listener = places.listen(address(n));
        assert_eq!(listener.local_addr().unwrap(), SocketAddr::new(address(n), port));
    }
}

/// `main` went red on "HTTPS at 127.0.0.1:21284: Address already in use": the port was picked, let go of, and bound
/// only as each server's router started.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_https_port_of_servers_taking_spreads_is_held_for_the_next_to_join() {
    let mut world = a_control_plane().await;
    spreads::joins(&mut world, "srv_1", 2048, 2).await;
    let port = world.channel.as_ref().unwrap().0[0].1.local_addr().unwrap().port();
    let taken = taken_by_another(port);
    spreads::joins(&mut world, "srv_2", 2048, 2).await;
    assert!(taken.is_empty(), "another scenario took {taken:?}");
}

/// The same for a server connected alone, whose HTTPS port was the kernel's to hand out at every other address.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_https_port_of_servers_whose_apps_have_networks_is_held_for_the_second() {
    let mut world = a_control_plane().await;
    world.apps_have_networks = true;
    let authority = std::sync::Arc::new(weft_adapter_fakes::TestCa::new().unwrap());
    builds::connect_a_server(&mut world, Some(authority)).await;
    let taken = taken_by_another(world.https.unwrap().port());
    crossing::a_second_server(&mut world).await;
    assert!(taken.is_empty(), "another scenario took {taken:?}");
}
