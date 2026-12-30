use std::collections::BTreeSet;

use super::*;
use crate::ids::{ProjectId, ServerId, ServiceId, TeamId};
use crate::{APP_PORTS, AppLimits, EnvTarget, Timestamp};

fn neon() -> &'static ServiceTemplate {
    catalog_entry(&TemplateId::parse("neon").unwrap()).unwrap()
}

/// Every template that has an image, with how it runs.
fn that_run() -> impl Iterator<Item = (&'static ServiceTemplate, &'static RuntimeSpec)> {
    catalog_entries().iter().filter_map(|entry| Some((entry, entry.runtime.as_ref()?)))
}

fn file(runtime: &RuntimeSpec, path: &str) -> &'static str {
    runtime.files.iter().find(|file| file.path == path).unwrap_or_else(|| panic!("no {path}")).contents
}

#[test]
fn catalog_ships_neon_coming_soon_with_its_runtime_written_down() {
    let entries = catalog_entries();
    let neon = catalog_entry(&TemplateId::parse("neon").unwrap()).expect("neon");
    assert_eq!(neon.status, TemplateStatus::ComingSoon);
    assert_eq!(neon.backup, BackupCapability::FULL);
    assert!(neon.exports.iter().any(|e| e.name == "DATABASE_URL"));
    assert!(neon.runtime.is_some());
    assert!(neon.recommended);

    let svix = catalog_entry(&TemplateId::parse("svix").unwrap()).expect("svix");
    assert_eq!(svix.status, TemplateStatus::ComingSoon);
    assert!(svix.recommended);

    assert!(entries.len() >= 20);
    assert_eq!(entries.iter().filter(|e| e.status == TemplateStatus::Available).count(), 0);
}

/// What is shown of a Postgres service hangs on these: with any of them its answers would say more than they did.
#[test]
fn postgres_has_no_address_no_update_in_place_and_nothing_to_say_of_its_backups() {
    let neon = neon();
    assert_eq!((neon.door, neon.updates_in_place), (None, false));
    assert_eq!((neon.runs_commands, neon.backup_holds), (false, None));
    assert!(!neon.has_newer_than(Some("postgres:15-alpine")));
}

#[test]
fn a_newer_image_is_there_for_a_service_made_with_another_whose_data_it_opens() {
    let made = ServiceTemplate { updates_in_place: true, ..neon().clone() };
    let newest = made.runtime.as_ref().unwrap().image;
    assert!(made.has_newer_than(Some("postgres:15-alpine")));
    assert!(!made.has_newer_than(Some(newest)));
    assert!(!made.has_newer_than(None), "with none written down it runs the template's");
    assert!(!ServiceTemplate { runtime: None, ..made }.has_newer_than(Some(newest)));
}

#[test]
fn available_templates_always_carry_a_runtime() {
    // REVIEW / decision 0214: never mark an unimplemented template Available (runtime required).
    for entry in catalog_entries() {
        if entry.status == TemplateStatus::Available {
            assert!(
                entry.runtime.is_some(),
                "{} is Available without a RuntimeSpec; keep ComingSoon until the agent can run it",
                entry.id
            );
        }
    }
}

#[test]
fn service_names_match_network_style_rules() {
    assert!(MarketplaceName::parse("shop-db").is_ok());
    assert!(MarketplaceName::parse("").is_err());
    assert!(MarketplaceName::parse("-bad").is_err());
    assert!(MarketplaceName::parse("Bad").is_err());
}

fn a_service(id: &str, name: &str, template: &str) -> MarketplaceService {
    MarketplaceService {
        id: ServiceId::parse(id).unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        name: MarketplaceName::parse(name).unwrap(),
        template: TemplateId::parse(template).unwrap(),
        status: ServiceStatus::Provisioning,
        server: None,
        image: None,
        memory_mb: None,
        port: None,
        work: None,
        sealed_password: vec![1, 2, 3],
        links: Default::default(),
        created_at: Timestamp::from_millis(0),
        detail: None,
    }
}

/// The port is the one in the app, never the one on the service's server.
#[test]
fn a_service_is_kept_out_only_by_another_on_its_port_where_it_is_to_be_linked() {
    use EnvTarget::{Preview, Production};
    let (shop, blog) = (ProjectId::parse("prj_shop").unwrap(), ProjectId::parse("prj_blog").unwrap());
    let linked = |mut service: MarketplaceService, port| {
        service.links.insert(MarketplaceLink { project: shop.clone(), target: Production });
        MarketplaceService { port, ..service }
    };
    let there = [
        linked(a_service("svc_h", "hooks", "svix"), Some(5432)),
        linked(a_service("svc_1", "shop-db", "neon"), Some(15_432)),
    ];
    let asks = |service: &MarketplaceService, project, targets: &[EnvTarget]| {
        service.port_taken(project, &targets.iter().copied().collect(), &there)
    };
    let other = a_service("svc_2", "other-db", "neon");
    let taken = PortTaken { port: 5432, target: Production, by: there[1].name.clone() };
    assert_eq!(asks(&other, &shop, &[Production]), Some(taken.clone()));
    assert_eq!(asks(&other, &shop, &[Production, Preview]), Some(taken));
    assert_eq!(asks(&other, &shop, &[Preview]), None);
    assert_eq!(asks(&other, &blog, &[Production]), None);
    assert_eq!(asks(&there[1], &shop, &[Production]), None, "its own link");
    assert_eq!(asks(&a_service("svc_3", "more-hooks", "svix"), &shop, &[Production]), None, "it has no port");
}

#[test]
fn a_change_moves_where_a_service_stands() {
    let mut service = a_service("svc_1", "shop-db", "neon");
    let (server, started) = (ServerId::parse("srv_1").unwrap(), ServiceChange::Started { port: 5432 });
    service.apply(&server, started.clone()).unwrap();
    assert_eq!((service.status, service.port), (ServiceStatus::Running, Some(5432)));
    assert_eq!(service.apply(&server, started), Err(ServiceStatus::Running), "one that runs does not start");
    // By name: the server's loopback, which this once was, is out of every app's reach.
    let exported = service.exported(neon(), "secret").unwrap();
    let url = "postgres://weft:secret@shop-db.services.internal:5432/neondb";
    let wanted = ExportedEnv { name: "DATABASE_URL".to_owned(), value: url.to_owned() };
    assert_eq!(exported, [wanted]);
    assert_eq!(crate::network::internal_target(&service.host()), None, "no project answers to it");
}

/// Decision 0214's conditions for a template to be `Available`, those that can be read off the catalog.
#[test]
fn an_available_template_lacks_nothing() {
    for entry in catalog_entries().iter().filter(|entry| entry.status == TemplateStatus::Available) {
        assert_eq!(entry.lacks(), [""; 0], "{} is not to be Available yet", entry.id);
    }
}

#[test]
fn changing_a_templates_status_alone_makes_nothing_provisionable() {
    let ids = catalog_entries().iter().map(|entry| entry.id.clone());
    for id in ids {
        let flipped =
            ServiceTemplate { status: TemplateStatus::Available, ..catalog_entry(&id).unwrap().clone() };
        assert!(!flipped.can_be_provisioned(), "{id} by its status alone");
    }
    let mut neon = catalog_entry(&TemplateId::parse("neon").unwrap()).unwrap().clone();
    neon.status = TemplateStatus::Available;
    let mut runs = |image| {
        neon.runtime.as_mut().unwrap().image = image;
        neon.can_be_provisioned()
    };
    assert!(
        !runs("postgres:16-alpine") && !runs("postgres@sha256:16") && !runs("postgres:16-alpine@sha256:")
    );
    assert!(runs(
        "postgres:16-alpine@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    ));
}

/// An app reaches each of its services at the service's port on its own loopback, where its own port is too. The root
/// runtime service starts no app that is linked to one on a port below 1024 (`LOWEST_INSIDE`, decision 2051).
#[test]
fn no_two_templates_want_the_same_port_and_none_wants_an_apps() {
    let mut taken = BTreeSet::from([80]);
    for (entry, runtime) in that_run() {
        assert!(taken.insert(runtime.port), "{}: {} is taken", entry.id, runtime.port);
        assert!(!(APP_PORTS.0..=APP_PORTS.1).contains(&runtime.port), "{}: an app may get it", entry.id);
        assert!(runtime.port >= 1024, "{}: no app linked to it would start", entry.id);
        let (HealthCheck::Tcp { port } | HealthCheck::Http { port, .. }) = runtime.health;
        assert_eq!(port, runtime.port, "{} is ready where it is reached", entry.id);
    }
}

#[test]
fn every_pattern_in_the_catalog_has_only_words_weft_knows() {
    for entry in catalog_entries() {
        assert!(
            entry.exports.is_empty() || entry.runtime.is_some(),
            "{} exports what nothing serves",
            entry.id
        );
        for exported in entry.exported("shop.services.internal", "secret") {
            let exported = exported.unwrap_or_else(|error| panic!("{}: {error}", entry.id));
            assert!(!exported.value.contains(['{', '}']), "{}: {}", entry.id, exported.name);
        }
    }
    for (entry, runtime) in that_run() {
        let Some(dumps) = &runtime.dumps else { continue };
        let mut commands = vec![dumps.write];
        match dumps.restore {
            RestoreBy::Run(command) => commands.push(command),
            RestoreBy::StartAnew { backup_at } => assert!(backup_at.starts_with('/'), "{}", entry.id),
        }
        for command in commands {
            let words = filled(command, "/dumps/one").unwrap_or_else(|error| panic!("{}: {error}", entry.id));
            assert!(words.iter().any(|word| word.contains("/dumps/one")), "{}: {words:?}", entry.id);
        }
    }
}

#[test]
fn a_pattern_is_filled_once_and_refuses_what_it_does_not_know() {
    let words = [("host", "db"), ("password", "{host}")];
    assert_eq!(Pattern("a {password}@{host}").fill(&words).unwrap(), "a {host}@db");
    for unknown in ["{user}@{host}", "{host", "{}", "{ host }"] {
        assert_eq!(Pattern(unknown).fill(&words), Err(UnknownWord(unknown)));
    }
}

#[test]
fn a_template_that_restores_lacks_the_commands_until_it_has_them() {
    let mut entry = neon().clone();
    assert_eq!(entry.lacks().len(), 1, "its digest: {:?}", entry.lacks());
    entry.runtime.as_mut().unwrap().dumps = None;
    assert!(entry.lacks().contains(&"how it is backed up and restored"));
    entry.backup = BackupCapability::NONE;
    assert_eq!(entry.lacks().len(), 1);
}

#[test]
fn postgres_lets_nobody_in_over_tcp_without_a_password_and_never_its_superuser() {
    let runtime = neon().runtime.as_ref().unwrap();
    assert_eq!(runtime.data, "/var/lib/postgresql/data");
    assert_eq!(runtime.limits, AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 256 });
    let variables = [
        Variable { name: "POSTGRES_PASSWORD", value: VariableValue::Password },
        Variable { name: "POSTGRES_INITDB_ARGS", value: VariableValue::Text("--auth-host=scram-sha-256") },
    ];
    assert_eq!(runtime.variables, variables);
    // The first line that fits a connection decides it.
    let rules = "local all all trust\nhost all postgres all reject\nhost all all all scram-sha-256\n";
    assert_eq!(file(runtime, "/etc/weft/pg_hba.conf"), rules);
    let command = ["sh", "/etc/weft/start.sh", "-c", "hba_file=/etc/weft/pg_hba.conf"];
    assert_eq!(runtime.command, command);
    let start = file(runtime, "/etc/weft/start.sh");
    assert!(start.ends_with("\nexec docker-entrypoint.sh postgres \"$@\"\n"), "{start}");
}

/// The adapter's `tests_marketplace_password.rs` runs it on a real Postgres, where it looks more often than here.
#[test]
fn postgres_has_its_password_set_back_at_each_start_and_within_a_minute_of_a_change() {
    let runtime = neon().runtime.as_ref().unwrap();
    let start = file(runtime, "/etc/weft/start.sh");
    assert!(start.contains("\nsh /etc/weft/keep-password.sh &\nexec "), "{start}");
    let keeps = file(runtime, "/etc/weft/keep-password.sh");
    // A look every 30 seconds, and a try before it that waits for 10 at most.
    assert!(
        keeps.contains("\n    sleep 30\ndone\n") && keeps.contains("statement_timeout = '10s'"),
        "{keeps}"
    );
}

/// The adapter's `tests_marketplace_shut.rs` runs both on a real Postgres.
#[test]
fn postgres_has_nothing_set_back_while_it_is_restored_and_keeps_the_settings_a_restore_leaves_to_the_app() {
    let runtime = neon().runtime.as_ref().unwrap();
    let keeps = file(runtime, "/etc/weft/keep-password.sh");
    let restores = file(runtime, "/etc/weft/restore.sh");
    assert!(keeps.contains(" flock -n \"$PGDATA/weft-first-start-done\" "), "{keeps}");
    let held = "\nset -e\nexec 9<\"$PGDATA/weft-first-start-done\"\nflock 9\n";
    assert!(restores.contains(held), "before all else: {restores}");
    let left = |script: &str| {
        let from = script.split_once("AND name NOT IN ('DateStyle', ").unwrap().1;
        from.split_once(')').unwrap().0.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert_eq!(left(keeps), left(restores));
}

/// Stopped halfway through its first start, the image serves at the next one with no role `weft`.
#[test]
fn postgres_is_never_served_when_its_first_start_did_not_finish() {
    let runtime = neon().runtime.as_ref().unwrap();
    let first = file(runtime, "/docker-entrypoint-initdb.d/weft.sh");
    let (made, mark) = first.trim_end().rsplit_once('\n').unwrap();
    assert_eq!(mark, "touch \"$PGDATA/weft-first-start-done\"");
    assert!(made.contains("\nset -e\n") && made.contains("ON_ERROR_STOP=1"), "a failure leaves no mark");
    assert!(made.contains(" NOSUPERUSER ") && made.contains("ALTER ROLE postgres PASSWORD NULL;"), "{made}");
    let start = file(runtime, "/etc/weft/start.sh");
    let refused = "if [ -e \"$PGDATA/PG_VERSION\" ] && [ ! -e \"$PGDATA/weft-first-start-done\" ]; then";
    assert!(start.contains(refused) && start.contains("\n    exit 1\n"), "{start}");
}

#[test]
fn postgres_is_dumped_whole_and_restored_as_its_owner_beside_what_is_there() {
    let runtime = neon().runtime.as_ref().unwrap();
    let dumps = runtime.dumps.as_ref().unwrap();
    let dump = ["pg_dump", "--username=weft_dump", "--format=custom", "--file=/d/1", "neondb"];
    assert_eq!(filled(dumps.write, "/d/1").unwrap(), dump);
    let RestoreBy::Run(restore) = dumps.restore else { panic!("in the running service") };
    assert_eq!(filled(restore, "/d/1").unwrap(), ["sh", "/etc/weft/restore.sh", "/d/1"]);
    let script = file(runtime, "/etc/weft/restore.sh");
    let read =
        "pg_restore --username=weft --dbname=neondb_new --no-owner --exit-on-error --single-transaction";
    let whole = script.find(read).expect(read);
    let swapped = script.find("RENAME TO neondb;").unwrap();
    assert!(script.contains("\nset -e\n") && whole < swapped, "the old one stays until the new one is whole");
    let none = format!(
        "if [ ! -e \"$dump\" ]; then\n    tidy\n    echo \"There is no dump to restore.\" >&2\n    exit {NOTHING_TO_RESTORE}\nfi\n"
    );
    assert!(script.find(&none).expect(&none) < script.find("pg_restore --list").unwrap(), "{script}");
    let no_template = script.find("IS_TEMPLATE false").unwrap();
    assert!(no_template < script.find("DROP DATABASE").unwrap(), "a template cannot be dropped");
}

/// Its memory is counted on the server it was given: started on another, it would take room there that nobody looked for.
#[test]
fn a_service_that_holds_memory_starts_only_on_its_own_server() {
    let on = |id: &str| ServerId::parse(id).unwrap();
    let started = ServiceChange::Started { port: 5432 };
    for given in [None, Some(on("srv_1"))] {
        let held = MarketplaceService {
            server: given,
            memory_mb: Some(512),
            ..super::work::tests::service(ServiceStatus::Provisioning)
        };
        let mut service = held.clone();
        assert_eq!(service.apply(&on("srv_2"), started.clone()), Err(ServiceStatus::Provisioning));
        assert_eq!(service, held, "nothing of it changed");
        let starts = held.server.is_some();
        assert_eq!(service.apply(&on("srv_1"), started.clone()).is_ok(), starts);
        assert_eq!(service.server, held.server);
    }
}

/// A late one would write over why the service failed, or say of one that runs that it is starting.
#[test]
fn how_far_a_start_is_counts_only_while_one_may_be_under_way() {
    use ServiceStatus::{BackingUp, Failed, Provisioning, Restoring, Running, Stopped};
    let server = ServerId::parse("srv_1").unwrap();
    for status in [Provisioning, Running, BackingUp, Restoring, Failed, Stopped] {
        let mut service = super::work::tests::service(status);
        service.detail = Some("as it was".to_owned());
        let before = service.clone();
        let said = service.apply(&server, ServiceChange::Progress("fetching its image".to_owned()));
        if matches!(status, Provisioning | Stopped) {
            let detail = Some("fetching its image".to_owned());
            assert_eq!((said, service), (Ok(()), MarketplaceService { detail, ..before }));
        } else {
            assert_eq!((said, service), (Err(status), before));
        }
    }
}
