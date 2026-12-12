use super::*;

fn key(team: &str, project: &str, environment: EnvTarget) -> AppKey {
    AppKey {
        team: TeamId::parse(team).unwrap(),
        project: ProjectSlug::parse(project).unwrap(),
        environment,
        generation: 0,
    }
}

fn rotated(times: u32) -> AppKey {
    AppKey { generation: times, ..key("team_a", "shop", EnvTarget::Production) }
}

fn production_at(generation: u32) -> ProductionKey {
    ProductionKey { generation, rotated: None }
}

#[test]
fn reads_back_the_names_and_signature_it_was_written_with() {
    let written = key("team_a", "shop", EnvTarget::Production).write(&[0x00, 0xab, 0xff]);
    assert_eq!(written, "wak1.team_a.shop.production.00abff");
    let read = AppKey::read(&written);
    assert_eq!(read, Some((key("team_a", "shop", EnvTarget::Production), vec![0x00, 0xab, 0xff])));
}

#[test]
fn signs_the_team_project_and_environment_so_none_can_be_swapped() {
    let one = key("team_a", "shop", EnvTarget::Production).message();
    assert_ne!(one, key("team_b", "shop", EnvTarget::Production).message());
    assert_ne!(one, key("team_a", "blog", EnvTarget::Production).message());
    assert_ne!(one, key("team_a", "shop", EnvTarget::Preview).message());
    let server = crate::server_key::ServerKey {
        team: TeamId::parse("team_a").unwrap(),
        server: crate::ids::ServerId::parse("shop").unwrap(),
    };
    assert_ne!(one, server.message(), "a server's signature never reads as an app's");
}

#[test]
fn reads_nothing_that_is_not_written_as_an_app_key() {
    for text in [
        "",
        "wsa1.team_a.srv_1.00",
        "wak1.team_a.shop.production",
        "wak1.team_a.shop.production.",
        "wak1.team_a.shop.production.abc",
        "wak1.team_a.shop.production.zz",
        "wak1.team_a.shop.production.00.00",
        "wak1.team_a.shop.staging.00",
        "wak1.team_a.Shop.production.00",
        "wak2.team_a.shop.production.00",
        "wak2.team_a.shop.production.0.00",
        "wak2.team_a.shop.production.01.00",
        "wak2.team_a.shop.production.+1.00",
        "wak2.team_a.shop.production.x.00",
        "wak2.team_a.shop.production.4294967296.00",
        "wak2.team_a.shop.production.1.",
        "wak2.team_a.shop.production.1.00.00",
        "wak1.team_a.shop.production.1.00",
    ] {
        assert_eq!(AppKey::read(text), None, "{text}");
    }
}

#[test]
fn queues_its_own_projects_jobs_from_production_and_nothing_else() {
    let production = key("team_a", "shop", EnvTarget::Production);
    assert_eq!(production.allows(AppAsks::Jobs { project: "shop" }), Ok(()));
    assert_eq!(
        production.allows(AppAsks::Jobs { project: "blog" }),
        Err(AppRefused::OtherProject("shop".to_owned()))
    );
    assert_eq!(production.allows(AppAsks::Other), Err(AppRefused::NotForApps));
    let preview = key("team_a", "shop", EnvTarget::Preview);
    assert_eq!(preview.allows(AppAsks::Jobs { project: "shop" }), Err(AppRefused::Preview));
}

#[test]
fn keeps_its_own_projects_blobs_from_production_and_never_a_previews_or_another_projects() {
    let production = key("team_a", "shop", EnvTarget::Production);
    assert_eq!(production.allows(AppAsks::Blobs { project: "shop" }), Ok(()));
    assert_eq!(
        production.allows(AppAsks::Blobs { project: "blog" }),
        Err(AppRefused::OtherProject("shop".to_owned()))
    );
    let preview = key("team_a", "shop", EnvTarget::Preview);
    let refused = preview.allows(AppAsks::Blobs { project: "shop" });
    assert_eq!(refused, Err(AppRefused::PreviewBlobs));
    assert!(refused.unwrap_err().to_string().contains("any branch's code"));
}

#[test]
fn writes_a_key_never_rotated_as_every_key_was_before_rotations() {
    let shop = key("team_a", "shop", EnvTarget::Production);
    assert_eq!(shop.message(), b"weft app key v1\nteam_a\nshop\nproduction");
    assert_eq!(shop.write(&[0x0f]), "wak1.team_a.shop.production.0f");
}

#[test]
fn reads_back_a_rotated_keys_generation_and_signs_it() {
    let written = rotated(3).write(&[0x00, 0xab]);
    assert_eq!(written, "wak2.team_a.shop.production.3.00ab");
    assert_eq!(AppKey::read(&written), Some((rotated(3), vec![0x00, 0xab])));
    assert_eq!(rotated(3).message(), b"weft app key v2\nteam_a\nshop\nproduction\n3");
    assert_ne!(rotated(3).message(), rotated(4).message(), "a generation cannot be swapped for another");
    assert_ne!(rotated(1).message(), rotated(0).message());
}

#[test]
fn takes_productions_key_only_while_its_generation_is_the_projects() {
    assert_eq!(rotated(0).current(&production_at(0)), Ok(()));
    assert_eq!(rotated(2).current(&production_at(2)), Ok(()));
    let refused = rotated(1).current(&production_at(2));
    assert_eq!(refused, Err(AppRefused::Rotated("shop".to_owned())));
    assert!(refused.unwrap_err().to_string().contains("shop's production key (WEFT_TOKEN) was rotated"));
    assert_eq!(
        rotated(3).current(&production_at(2)),
        Err(AppRefused::Rotated("shop".to_owned())),
        "a generation the project never reached, as a project made again under the same name, is refused too"
    );
    let preview = key("team_a", "shop", EnvTarget::Preview);
    assert_eq!(preview.current(&production_at(2)), Ok(()), "a preview's key is never rotated");
}

#[test]
fn production_holds_the_key_in_use_when_its_revision_was_given_this_generation() {
    let never = production_at(0);
    assert!(never.held_by(None), "built before keys were rotated: generation 0's key");
    assert!(never.held_by(Some(0)));
    let twice = production_at(2);
    assert!(twice.held_by(Some(2)));
    assert!(!twice.held_by(Some(1)));
    assert!(!twice.held_by(None));
}
