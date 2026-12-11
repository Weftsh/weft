use super::*;

fn key(team: &str, server: &str, stamp: u64) -> InstallKey {
    InstallKey { team: TeamId::parse(team).unwrap(), server: ServerId::parse(server).unwrap(), stamp }
}

#[test]
fn reads_back_the_names_stamp_and_signature_it_was_written_with() {
    let written = key("team_a", "srv_1", 1_765_000_000_123).write(&[0x00, 0xab, 0xff]);
    assert_eq!(written, "wse1.team_a.srv_1.1765000000123.00abff");
    assert_eq!(
        InstallKey::read(&written),
        Some((key("team_a", "srv_1", 1_765_000_000_123), vec![0x00, 0xab, 0xff]))
    );
}

#[test]
fn signs_the_team_server_and_stamp_apart_from_a_servers_own_key() {
    let one = key("team_a", "srv_1", 5).message();
    assert_ne!(one, key("team_b", "srv_1", 5).message());
    assert_ne!(one, key("team_a", "srv_2", 5).message());
    assert_ne!(one, key("team_a", "srv_1", 6).message());
    assert_ne!(one, key("team_a", "srv_1", 5).holder().message(), "never a server key's message");
}

#[test]
fn reads_nothing_that_is_not_written_as_an_install_key() {
    for text in [
        "",
        "wse1.team_a.srv_1.5",
        "wse1.team_a.srv_1.5.",
        "wse1.team_a.srv_1.5.abc",
        "wse1.team_a.srv_1.5.zz",
        "wse1.team_a.srv_1.5.00.00",
        "wse1.team_a.srv_1.0.00",
        "wse1.team_a.srv_1.+5.00",
        "wse1.team_a.srv_1.-5.00",
        "wse1.team_a.srv_1.99999999999999999999.00",
        "wsa1.team_a.srv_1.5.00",
        "wsa1.team_a.srv_1.00",
        "wse1.Team A.srv_1.5.00",
        "wse1.team_a..5.00",
    ] {
        assert_eq!(InstallKey::read(text), None, "{text}");
    }
}

#[test]
fn either_kind_of_key_names_its_holder() {
    let install = key("team_a", "srv_1", 5);
    assert_eq!(ServerKey::holder(&install.write(&[1])), Some(install.holder()));
    assert_eq!(ServerKey::holder(&install.holder().write(&[1])), Some(install.holder()));
    assert_eq!(ServerKey::holder("features-agent-token"), None);
}

#[test]
fn accepts_an_install_key_until_the_own_key_is_used_after_it() {
    let fresh = InstallStamps::default();
    let accepted = fresh.accept(5).unwrap();
    assert_eq!(accepted, InstallStamps { used: 5, sealed: 0 });
    // The answer was lost: the agent asks again with the same key, and is answered again.
    assert_eq!(accepted.accept(5), Some(accepted));
    let sealed = accepted.own_key_used();
    assert_eq!(sealed, InstallStamps { used: 5, sealed: 5 });
    assert_eq!(sealed.accept(5), None, "its own install's key is dead");
    assert_eq!(sealed.accept(3), None, "and every one made before it");
}

#[test]
fn an_install_made_since_keeps_working_when_an_older_request_seals() {
    // The server was installed again (stamp 9) before its old agent's request with the own key was served.
    let installed_again = InstallStamps { used: 5, sealed: 5 };
    assert!(installed_again.accepts(9));
    assert_eq!(installed_again.own_key_used(), installed_again, "seals only what was in use");
    let accepted = installed_again.accept(9).unwrap();
    assert_eq!(accepted.used, 9);
    assert_eq!(accepted.own_key_used().accept(9), None);
}

#[test]
fn the_own_key_seals_nothing_when_no_install_key_was_accepted() {
    // A server installed before install keys calls with its own key alone.
    assert_eq!(InstallStamps::default().own_key_used(), InstallStamps::default());
}
