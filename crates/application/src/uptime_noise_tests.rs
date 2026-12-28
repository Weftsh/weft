use std::time::Duration;

use weft_domain::{
    AlertEnd, DEFAULT_DOWNTIME_ALERT_DELAY, DEPLOY_ALERT_GRACE, EmailAddress, Project, Revision, RevisionId,
    RevisionStatus, TeamAlertSettings, TeamId, uptime_incident_key,
};
use weft_ports::{AlertStore, Clock, DeploymentStore, ProjectStore};
use weft_testkit::block_on;

use super::{World, confirm_alerts, due_whats, status};

fn mark_down_mailed(world: &World, shop: &Project, alert: &weft_domain::Alert) {
    let address = EmailAddress::parse("ops@example.com").unwrap();
    assert!(block_on(world.activity.mailed(alert, &address, world.clock.now())).unwrap());
    block_on(world.activity.end_alert(alert, AlertEnd::Sent)).unwrap();
    block_on(world.activity.note_incident(&shop.team, &uptime_incident_key(&shop.id), world.clock.now()))
        .unwrap();
}

#[test]
fn downtime_mail_waits_for_the_configured_delay_then_recovery_needs_a_mailed_down() {
    let world = World::new();
    confirm_alerts(&world);
    // Turn deploy-pause off so this case measures only the downtime delay.
    block_on(world.activity.set_team_alert_settings(
        &TeamId::parse("team_acme").unwrap(),
        &TeamAlertSettings::from_stored(DEFAULT_DOWNTIME_ALERT_DELAY.as_secs(), false),
    ))
    .unwrap();
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, status(200));
    world.check(&shop, status(502));
    world.check(&shop, status(502));
    assert!(due_whats(&world).is_empty());
    world.clock.advance(DEFAULT_DOWNTIME_ALERT_DELAY);
    let claimed =
        block_on(world.activity.claim_alerts(world.clock.now(), Duration::from_secs(60), 1)).unwrap();
    assert_eq!(claimed.len(), 1);
    assert!(claimed[0].entry.what.contains("production is down"));
    mark_down_mailed(&world, &shop, &claimed[0]);
    world.check(&shop, status(200));
    assert!(due_whats(&world)[0].contains("back up"));
}

#[test]
fn recovery_inside_the_delay_and_a_muted_project_mail_nothing() {
    let world = World::new();
    confirm_alerts(&world);
    block_on(world.activity.set_team_alert_settings(
        &TeamId::parse("team_acme").unwrap(),
        &TeamAlertSettings::from_stored(DEFAULT_DOWNTIME_ALERT_DELAY.as_secs(), false),
    ))
    .unwrap();
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, status(200));
    world.check(&shop, status(502));
    world.check(&shop, status(502));
    world.check(&shop, status(200));
    world.clock.advance(DEFAULT_DOWNTIME_ALERT_DELAY);
    assert!(due_whats(&world).is_empty());
    block_on(world.projects.set_uptime_alerts_enabled(&shop.id, false)).unwrap();
    let muted = block_on(world.projects.by_id(&shop.id)).unwrap().unwrap();
    world.check(&muted, status(502));
    world.check(&muted, status(502));
    world.clock.advance(DEFAULT_DOWNTIME_ALERT_DELAY);
    assert!(due_whats(&world).is_empty());
}

#[test]
fn team_and_project_delay_and_deploy_pause() {
    let world = World::new();
    confirm_alerts(&world);
    block_on(world.activity.set_team_alert_settings(
        &TeamId::parse("team_acme").unwrap(),
        &TeamAlertSettings::from_stored(60, true),
    ))
    .unwrap();
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, status(200));
    // A new production build (promotion) starts after the baseline: deploy-pause holds mail.
    block_on(world.deployments.add_revision(Revision {
        id: RevisionId::parse("rev_next").unwrap(),
        project: shop.id.clone(),
        branch: "main".to_owned(),
        environment: weft_domain::EnvTarget::Production,
        commit: None,
        commit_message: None,
        status: RevisionStatus::Building,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        promoted_from: None,
        stops: 0,
        removed: None,
        created_at: world.clock.now(),
    }))
    .unwrap();
    world.check(&shop, status(502));
    world.check(&shop, status(502));
    world.clock.advance(Duration::from_secs(60));
    assert!(due_whats(&world).is_empty(), "deploy pause still holds while building");
    world.clock.advance(DEPLOY_ALERT_GRACE);
    assert_eq!(due_whats(&world).len(), 1);
    block_on(world.projects.set_downtime_alert_delay_seconds(&shop.id, Some(120))).unwrap();
    let shop = block_on(world.projects.by_id(&shop.id)).unwrap().unwrap();
    assert_eq!(shop.downtime_alert_delay_seconds, Some(120));
}

#[test]
fn recovery_mail_can_be_turned_off_after_a_mailed_down() {
    let world = World::new();
    confirm_alerts(&world);
    block_on(world.activity.set_team_alert_settings(
        &TeamId::parse("team_acme").unwrap(),
        &TeamAlertSettings::from_stored(60, false),
    ))
    .unwrap();
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, status(200));
    world.check(&shop, status(502));
    world.check(&shop, status(502));
    world.clock.advance(Duration::from_secs(60));
    let claimed =
        block_on(world.activity.claim_alerts(world.clock.now(), Duration::from_secs(60), 1)).unwrap();
    mark_down_mailed(&world, &shop, &claimed[0]);
    block_on(world.projects.set_uptime_recovery_alerts(&shop.id, false)).unwrap();
    let shop = block_on(world.projects.by_id(&shop.id)).unwrap().unwrap();
    world.check(&shop, status(200));
    assert!(due_whats(&world).is_empty(), "recovery mail is off");
}

/// The check that takes production down is kept only with what the team is told, in the log and by mail: a store that
/// fails on the way leaves the next check to find it down, and to tell them once.
#[test]
fn an_outage_the_store_lost_on_the_way_is_told_at_the_next_check() {
    let world = World::new();
    confirm_alerts(&world);
    let shop = world.project("prj_shop", "shop", true);
    world.check(&shop, status(200));
    world.check(&shop, status(502));
    world.activity.fail_next_word();
    world.clock.advance(Duration::from_secs(60));
    world.probe.will(status(502));
    assert!(block_on(world.uptime().check(&shop, &world.probe, &world.activity)).is_err());
    assert!(world.log().is_empty());
    let checked = world.check(&shop, status(502)).unwrap();
    assert!(matches!(checked.change, Some(weft_domain::UptimeChange::Down { .. })), "{checked:?}");
    assert_eq!(world.check(&shop, status(502)).unwrap().change, None, "once");
    assert_eq!(world.log().len(), 1, "{:?}", world.log());
    world.clock.advance(DEPLOY_ALERT_GRACE + DEFAULT_DOWNTIME_ALERT_DELAY);
    assert_eq!(due_whats(&world).len(), 1, "one mail of it");
}
