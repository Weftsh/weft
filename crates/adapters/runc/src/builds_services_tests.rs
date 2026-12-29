//! A command that runs as its app does reaches the app's services, and a build's commands do not (decision 2051): real
//! containers, run as root as `builds_tests.rs`'s are.

use std::path::Path;

use weft_ports::{CommandRunner, CommandServices, CommandSpec, ServicePort};

use super::super::tests::{Fixture, fixture, plain};
use crate::calls_tests::{name_in_place, service_on};

/// Says what `shop-db.services.internal` says on 5432, as a migration would by the name in `DATABASE_URL`.
const ASK: &str =
    "exec 3<>/dev/tcp/shop-db.services.internal/5432 && read -r said <&3 && echo \"heard $said\"";

/// The way to `ports`, by a hosts file that names `shop-db` as the agent's does.
fn way(fixture: &Fixture, ports: Vec<ServicePort>) -> CommandServices {
    let hosts = fixture.dir.path().join("calls-hosts");
    std::fs::write(&hosts, "").unwrap();
    name_in_place(&hosts, &["shop-db.services"]);
    std::fs::set_permissions(&hosts, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    CommandServices { hosts, ports }
}

/// Bash's filesystem at `rootfs`, and the path of its program there.
fn bash_in(rootfs: &Path) -> String {
    crate::image::tests::image_of("/bin/bash", rootfs)
}

/// The three roots a command has: the server's system, an image's filesystem and a system's.
pub(crate) fn reaches_its_service_and_a_build_does_not(fixture: &Fixture) {
    let checkout = fixture.checkout("rev_1");
    let image = checkout.join(".weft-image/rootfs");
    let system = fixture.dir.path().join("systems/ruby/rootfs");
    let on_the_server = format!("bash -c '{ASK}'");
    let in_the_image = format!("{} -c '{ASK}'", bash_in(&image));
    let on_the_system = format!("{} -c '{ASK}'", bash_in(&system));
    // Every container starts with `sh`.
    crate::image::tests::image_of("/bin/sh", &image);
    crate::image::tests::image_of("/bin/sh", &system);
    let env = [("PATH".to_owned(), "/bin:/usr/bin".to_owned())];
    let way = way(fixture, vec![service_on(5432, "postgres"), service_on(6379, "valkey")]);
    for (what, spec) in [
        ("on the server's system", plain(&on_the_server, &checkout)),
        (
            "against an image",
            CommandSpec {
                dir: &image,
                env: &env,
                image_root: Some(&image),
                ..plain(&in_the_image, &checkout)
            },
        ),
        ("on a system", CommandSpec { system_root: Some(&system), ..plain(&on_the_system, &checkout) }),
    ] {
        let ran = fixture.runner.run(&CommandSpec { services: Some(&way), ..spec }).unwrap();
        assert_eq!((ran.succeeded, ran.output_tail.as_str()), (true, "heard postgres"), "{what}");
        let ran = fixture.runner.run(&spec).unwrap();
        assert!(!ran.succeeded && !ran.output_tail.contains("heard"), "{what}: {}", ran.output_tail);
        // Nor by the address the name leads to.
        let by_address = spec.command.replace("shop-db.services.internal", "127.0.0.1");
        let ran = fixture.runner.run(&CommandSpec { command: &by_address, ..spec }).unwrap();
        assert!(ran.output_tail.contains("Connection refused"), "{what}: {}", ran.output_tail);
    }
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn a_command_that_runs_as_the_app_reaches_its_service_by_name_and_a_builds_command_does_not() {
    reaches_its_service_and_a_build_does_not(&fixture());
}

/// An app starts without the second; a migration would run against the first one's database.
#[test]
fn a_command_does_not_start_without_a_way_to_each_of_its_services() {
    let mut fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let to = |inside, on_server| ServicePort { inside, on_server };
    let refused = |fixture: &Fixture, ports| {
        let way = way(fixture, ports);
        let spec = CommandSpec { services: Some(&way), ..plain("touch ran", &checkout) };
        fixture.runner.run(&spec).unwrap_err().reason
    };
    let why = refused(&fixture, vec![to(5432, 21901), to(5432, 21902)]);
    assert!(
        why.ends_with("no way to its service on port 5432: another of its services has that port"),
        "{why}"
    );
    fixture.runner.passed = vec![("HTTPS_PROXY".to_owned(), "http://127.0.0.1:3128/".to_owned())];
    let why = refused(&fixture, vec![to(3128, 21901)]);
    assert!(why.ends_with("no way to its service on port 3128: that port leads elsewhere already"), "{why}");
    assert!(!checkout.join("ran").exists());
}
