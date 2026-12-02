use proptest::prelude::*;

use super::*;

fn label(name: &str) -> ServerLabel {
    ServerLabel::parse(name).unwrap()
}

fn server(id: &str, labels: &[&str], online: bool, total: u64, reserved: u64) -> ServerCapacity {
    ServerCapacity {
        id: ServerId::parse(id).unwrap(),
        labels: labels.iter().map(|l| label(l)).collect(),
        online,
        memory_total_mb: total,
        memory_reserved_mb: reserved,
    }
}

fn need(name: &str, memory_mb: u64) -> Need {
    Need { label: label(name), memory_mb }
}

#[test]
fn places_on_the_labelled_server_with_the_most_room() {
    let servers = [
        server("s1", &["prod"], true, 4096, 3000),
        server("s2", &["prod"], true, 4096, 1000),
        server("s3", &["preview"], true, 8192, 0),
    ];
    assert_eq!(place(&need("prod", 512), &servers), Ok(ServerId::parse("s2").unwrap()));
}

#[test]
fn breaks_ties_by_the_lowest_id() {
    let servers = [server("s2", &["prod"], true, 1024, 0), server("s1", &["prod"], true, 1024, 0)];
    assert_eq!(place(&need("prod", 512), &servers), Ok(ServerId::parse("s1").unwrap()));
}

#[test]
fn explains_why_nothing_fits() {
    let none = place(&need("build", 256), &[server("s1", &["prod"], true, 1024, 0)]);
    assert_eq!(none, Err(NoPlacement::NoServerWithLabel("build".to_owned())));

    let offline = place(&need("prod", 256), &[server("s1", &["prod"], false, 1024, 0)]);
    assert_eq!(offline, Err(NoPlacement::AllOffline("prod".to_owned())));

    let full = place(&need("prod", 900), &[server("s1", &["prod"], true, 1024, 512)]);
    assert_eq!(
        full,
        Err(NoPlacement::NotEnoughMemory { label: "prod".to_owned(), need_mb: 900, most_free_mb: 512 })
    );
    assert_eq!(
        full.unwrap_err().to_string(),
        "no server labelled `prod` has 900 MB free (the most free is 512 MB)"
    );
}

/// Servers with unique ids, as a team's servers always have.
fn any_servers() -> impl Strategy<Value = Vec<ServerCapacity>> {
    let one = (
        prop::sample::subsequence(vec!["prod", "preview", "build"], 0..=3),
        any::<bool>(),
        0..8192u64,
        0..8192u64,
    );
    prop::collection::vec(one, 0..8).prop_map(|specs| {
        specs
            .into_iter()
            .enumerate()
            .map(|(i, (labels, online, total, reserved))| {
                server(&format!("s{i}"), &labels, online, total, reserved)
            })
            .collect()
    })
}

proptest! {
    #[test]
    fn a_chosen_server_always_fits_and_none_fits_better(
        servers in any_servers(),
        memory in 0..4096u64,
    ) {
        let need = need("prod", memory);
        match place(&need, &servers) {
            Ok(id) => {
                let chosen = servers.iter().find(|s| s.id == id).unwrap();
                prop_assert!(chosen.fits(&need));
                prop_assert!(servers.iter().filter(|s| s.fits(&need)).all(|s| s.free_mb() <= chosen.free_mb()));
            }
            Err(_) => prop_assert!(servers.iter().all(|s| !s.fits(&need))),
        }
    }
}
