use super::*;
use crate::env::EnvTarget;
use crate::host_tls::SaidTls;
use crate::ids::{MoveId, ProjectId, ServerId, TeamId};
use crate::moves::{MoveCause, MovePhase};

const NOW: Timestamp = Timestamp::from_millis(50_000);

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn placed(project: &str, environment: EnvTarget, on: &str) -> Placement {
    Placement {
        project: ProjectId::parse(project).unwrap(),
        environment,
        server: server(on),
        memory_mb: 512,
        placed_at: NOW,
    }
}

/// `app`'s move from srv_1 to srv_2.
fn a_move(app: &Placement, phase: MovePhase, led_at: Option<Timestamp>) -> Move {
    Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: app.project.clone(),
        environment: app.environment,
        from: server("srv_1"),
        to: server("srv_2"),
        memory_mb: 512,
        phase,
        cause: MoveCause::Drain,
        booked_at: NOW,
        changed_at: NOW,
        names_at: None,
        led_at,
        why: None,
    }
}

#[test]
fn an_app_that_switched_leads_visitors_to_the_server_it_left_until_its_move_is_led() {
    use EnvTarget::{Preview, Production};
    let production = placed("shop", Production, "srv_2");
    let previews = placed("shop", Preview, "srv_2");
    let blog = placed("blog", Production, "srv_2");
    let all = vec![production.clone(), previews.clone(), blog.clone()];
    for phase in [MovePhase::Switched, MovePhase::Started] {
        let of_production = a_move(&production, phase, None);
        let back = Placement { server: server("srv_1"), ..production.clone() };
        let led = as_led(all.clone(), std::slice::from_ref(&of_production));
        assert_eq!(led, [back.clone(), previews.clone(), blog.clone()], "{phase:?}: production alone");

        let of_previews = a_move(&previews, phase, Some(NOW));
        let led = as_led(all.clone(), &[of_production.clone(), of_previews]);
        assert_eq!(led, [back, previews.clone(), blog.clone()], "{phase:?}: previews are led already");

        let of_previews = a_move(&previews, phase, None);
        let back = Placement { server: server("srv_1"), ..previews.clone() };
        let led = as_led(all.clone(), &[Move { led_at: Some(NOW), ..of_production }, of_previews]);
        assert_eq!(led, [production.clone(), back, blog.clone()], "{phase:?}: and the other way round");
    }
}

#[test]
fn a_move_before_its_switch_or_over_leads_nobody_elsewhere() {
    for (phase, on) in [
        (MovePhase::Booked, "srv_1"),
        (MovePhase::Staged, "srv_1"),
        (MovePhase::Done, "srv_2"),
        (MovePhase::Cancelled, "srv_1"),
        (MovePhase::Cancelled, "srv_2"),
    ] {
        let app = placed("shop", EnvTarget::Production, on);
        assert_eq!(as_led(vec![app.clone()], &[a_move(&app, phase, None)]), [app], "{phase:?} on {on}");
    }
}

/// The placements and the moves are two reads: a failover between them has placed the app on a third server.
#[test]
fn an_app_that_is_on_neither_server_of_its_move_stays_where_it_is() {
    let app = placed("shop", EnvTarget::Production, "srv_3");
    assert_eq!(as_led(vec![app.clone()], &[a_move(&app, MovePhase::Switched, None)]), [app]);
}

fn active(host: &str, not_after: u64) -> SaidTls {
    let host = host.to_owned();
    SaidTls { host, state: "active".to_owned(), not_after: Some(not_after), ..SaidTls::default() }
}

fn waiting(host: &str, observed: &[&str]) -> SaidTls {
    SaidTls {
        host: host.to_owned(),
        state: "waiting_dns".to_owned(),
        observed: observed.iter().map(|&address| address.to_owned()).collect(),
        expected: vec!["203.0.113.50".to_owned()],
        ..SaidTls::default()
    }
}

fn refused(host: &str) -> SaidTls {
    SaidTls { host: host.to_owned(), state: "refused".to_owned(), failures: Some(2), ..SaidTls::default() }
}

const SHOP: &str = "shop.example.com";
const WWW: &str = "www.example.com";

/// What the new server lacks of `SHOP` and `WWW`, by what the old and the new one say.
fn lacks(old: Vec<SaidTls>, new: Vec<SaidTls>) -> Vec<&'static str> {
    lacking(&ServerTls::held(old), &ServerTls::held(new), [SHOP, WWW], NOW)
}

#[test]
fn a_name_lacks_its_certificate_until_the_new_server_has_one_in_force() {
    let old = || vec![active(SHOP, 90_000), active(WWW, 90_000)];
    assert_eq!(lacks(old(), vec![]), [SHOP, WWW], "it says nothing of either");
    assert_eq!(lacks(old(), vec![active(SHOP, 90_000)]), [WWW]);
    assert_eq!(lacks(old(), vec![active(SHOP, 90_000), waiting(WWW, &[])]), [WWW], "no address was found");
    assert_eq!(lacks(old(), vec![active(SHOP, 90_000), refused(WWW)]), [WWW], "refused");
    assert_eq!(lacks(old(), vec![active(SHOP, 90_000), active(WWW, 50_000)]), [WWW], "it has run out");
    assert!(lacks(old(), vec![active(SHOP, 90_000), active(WWW, 50_001)]).is_empty());
}

#[test]
fn a_name_the_old_server_has_no_certificate_in_force_for_is_not_lacking() {
    assert_eq!(lacks(vec![active(SHOP, 90_000), refused(WWW)], vec![]), [SHOP], "it was refused one");
    assert_eq!(lacks(vec![active(SHOP, 90_000), active(WWW, 50_000)], vec![]), [SHOP], "it has run out");
    assert!(lacks(vec![], vec![]).is_empty(), "it says nothing at all");
}

#[test]
fn a_name_of_another_app_is_not_looked_at() {
    let blog = || active("blog.example.com", 90_000);
    assert_eq!(lacks(vec![active(SHOP, 90_000), blog()], vec![]), [SHOP]);
    assert!(lacks(vec![blog()], vec![]).is_empty(), "nothing is said of any of the app's names");
}

#[test]
fn a_name_that_dns_leads_elsewhere_is_not_lacking() {
    let elsewhere = waiting(WWW, &["198.51.100.10"]);
    assert_eq!(lacks(vec![active(SHOP, 90_000), active(WWW, 90_000)], vec![elsewhere]), [SHOP]);
}
