use super::*;
use crate::Timestamp;
use crate::ids::{ServerId, ServiceId, TeamId};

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

#[test]
fn a_change_moves_where_a_service_stands() {
    let mut service = MarketplaceService {
        id: ServiceId::parse("svc_1").unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        name: MarketplaceName::parse("shop-db").unwrap(),
        template: TemplateId::parse("neon").unwrap(),
        status: ServiceStatus::Provisioning,
        server: None,
        port: None,
        work: None,
        sealed_password: vec![1, 2, 3],
        links: Default::default(),
        created_at: Timestamp::from_millis(0),
        detail: None,
    };
    let started = ServiceChange::Started { server: ServerId::parse("srv_1").unwrap(), port: 5432 };
    service.apply(started.clone()).unwrap();
    assert_eq!((service.status, service.port), (ServiceStatus::Running, Some(5432)));
    assert_eq!(service.apply(started), Err(ServiceStatus::Running), "one that runs does not start");
    // By name: the server's loopback, which this once was, is out of every app's reach.
    assert_eq!(
        service.postgres_url("secret", 5432),
        "postgres://weft:secret@shop-db.services.internal:5432/neondb"
    );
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
