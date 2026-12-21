use super::*;
use crate::Timestamp;
use crate::ids::{ServerId, ServiceId, TeamId};

#[test]
fn catalog_ships_neon_coming_soon_with_runtime_ready_for_phase_two() {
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
    assert_eq!(
        MarketplaceService::postgres_url("weft", "secret", "127.0.0.1", 5432, "neondb"),
        "postgres://weft:secret@127.0.0.1:5432/neondb"
    );
}
