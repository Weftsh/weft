//! Each sentence, word for word. shop runs on srv_1, which has room for 1200 MB for it, and needs 2048.

use super::*;
use crate::abuse::TakenDownBy;
use crate::{CustomDomain, ProjectId, Timestamp};

fn id(server: &str) -> ServerId {
    ServerId::parse(server).unwrap()
}

fn ids(servers: &[&str]) -> Vec<ServerId> {
    servers.iter().map(|server| id(server)).collect()
}

fn short(environment: EnvTarget) -> ShortWhereItRuns {
    let app = ProjectSlug::parse("shop").unwrap();
    ShortWhereItRuns { app, environment, need_mb: 2048, server: id("srv_1"), room_mb: 1200 }
}

fn to(server: &str) -> MemoryMove {
    MemoryMove::To { server: id(server), memory_mb: 2048 }
}

fn stays(why: Stays) -> MemoryMove {
    MemoryMove::Stays { memory_mb: 2048, why }
}

fn moving(to: &str, cause: MoveCause, memory_mb: u64) -> MemoryMove {
    stays(Stays::Moving { to: id(to), cause, memory_mb })
}

fn cancelled(why: Option<&str>) -> MemoryMove {
    stays(Stays::Cancelled { server: id("srv_2"), why: why.map(str::to_owned) })
}

const SHORT: &str = "shop needs 2048 MB, and srv_1, where it runs, has room for 1200 MB";
const ONCE_OVER: &str = "shop needs 2048 MB, and srv_1, where it runs, has room for 1200 MB: it moves once the move \
                         under way is over";

fn says(cases: &[(MemoryMove, &str)], environment: EnvTarget) {
    for (decided, words) in cases {
        assert_eq!(short(environment).said(decided, None), *words, "{decided:?}");
    }
}

#[test]
fn a_deploy_says_that_its_app_moves_or_why_it_stays() {
    let domain = CustomDomain::parse("shop.example", &[]).unwrap();
    let as_before = format!("{SHORT}: lower its memory, or make room there");
    let older = |servers: &[&str]| stays(Stays::OlderAgents(ids(servers)));
    says(
        &[
            (to("srv_2"), &format!("{SHORT}: it moves to srv_2 first")),
            (
                moving("srv_2", MoveCause::Memory, 2048),
                "shop is moving to srv_2, which has room for its 2048 MB: the deploy starts once it is there",
            ),
            (stays(Stays::AwaitsMove { server: id("srv_2") }), ONCE_OVER),
            (moving("srv_2", MoveCause::Drain, 512), ONCE_OVER),
            (
                stays(Stays::NoRoom { most_free_mb: 700, server: id("srv_2") }),
                "shop needs 2048 MB, and no server has that much free (the most is 700 MB on srv_2): lower its memory, \
                 or connect a server",
            ),
            (
                older(&["srv_3"]),
                "shop needs 2048 MB, and the only server with that much free, srv_3, has an agent from before an app \
                 could have its own memory: update that agent, lower shop's memory, or connect a server",
            ),
            (
                older(&["srv_3", "srv_4"]),
                "shop needs 2048 MB, and the servers with that much free, srv_3 and srv_4, have agents from before an \
                 app could have its own memory: update one of them, lower shop's memory, or connect a server",
            ),
            (
                stays(Stays::Pinned(domain)),
                "shop needs 2048 MB, which srv_1 has no room for, and it has a custom domain that reaches it by \
                 srv_1's address (shop.example), which only its owner can point at another server: lower its memory, \
                 or make room on srv_1",
            ),
            (
                stays(Stays::OnlyBuildHere),
                "shop needs 2048 MB, which srv_1 has no room for, and no other server can get its build, which was \
                 deployed from a folder: lower its memory, or make room on srv_1",
            ),
            (stays(Stays::BuildUnknown), &as_before),
            (
                stays(Stays::OtherProcessor(ids(&["srv_3"]))),
                "shop needs 2048 MB, and the only server with that much free, srv_3, has another kind of processor than \
                 srv_1, so what runs now may not run there: lower its memory, or connect a server",
            ),
            (
                cancelled(Some("srv_2 could not stage its build: no space left on device")),
                "shop needs 2048 MB, which srv_1 has no room for, and it could not move to srv_2 (srv_2 could not stage \
                 its build: no space left on device): deploy it again to try once more, lower its memory, or connect a \
                 server",
            ),
            (
                stays(Stays::Draining),
                &format!(
                    "{SHORT}: srv_1 is being drained, so the deploy is looked at again where the drain moves shop"
                ),
            ),
            (
                stays(Stays::RunsSpread(ids(&["srv_2"]))),
                "shop needs 2048 MB, and the only server with that much free, srv_2, already runs part of it: lower its \
                 memory, or connect a server",
            ),
            (
                stays(Stays::NoOtherServer),
                "shop needs 2048 MB, which srv_1 has no room for, and no other server takes it: lower its memory, or \
                 connect a server",
            ),
        ],
        EnvTarget::Production,
    );
}

#[test]
fn a_taken_down_projects_deploy_says_what_a_refused_one_is_told() {
    let project = ProjectId::parse("prj_shop").unwrap();
    let (by, at) = (TakenDownBy::Operator, Timestamp::from_millis(0));
    let down = Takedown { project, by, reason: "phishing".to_owned(), at };
    let said = short(EnvTarget::Production).said(&stays(Stays::TakenDown), Some(&down));
    assert_eq!(said, down.refusal("shop"));
}

/// Its last move is not over though it runs there, or holds less than its project says since: it takes another.
#[test]
fn a_move_that_does_not_end_the_wait_is_not_said_to() {
    let there = ShortWhereItRuns { server: id("srv_2"), ..short(EnvTarget::Production) };
    let moved = moving("srv_2", MoveCause::Memory, 2048);
    assert_eq!(there.said(&moved, None), ONCE_OVER.replace("srv_1", "srv_2"));
    says(&[(moving("srv_2", MoveCause::Memory, 1536), ONCE_OVER)], EnvTarget::Production);
}

#[test]
fn several_servers_and_a_cancelled_move_with_no_reason_read_as_well() {
    says(
        &[
            (
                stays(Stays::OtherProcessor(ids(&["srv_3", "srv_4"]))),
                "shop needs 2048 MB, and the servers with that much free, srv_3 and srv_4, have another kind of \
                 processor than srv_1, so what runs now may not run there: lower its memory, or connect a server",
            ),
            (
                stays(Stays::RunsSpread(ids(&["srv_2", "srv_3", "srv_4"]))),
                "shop needs 2048 MB, and the servers with that much free, srv_2, srv_3 and srv_4, already run part of \
                 it: lower its memory, or connect a server",
            ),
            (
                cancelled(None),
                "shop needs 2048 MB, which srv_1 has no room for, and it could not move to srv_2: deploy it again to \
                 try once more, lower its memory, or connect a server",
            ),
        ],
        EnvTarget::Production,
    );
}

#[test]
fn previews_are_spoken_of_as_many() {
    let short = "shop's previews need 2048 MB, and srv_1, where they run, has room for 1200 MB";
    says(
        &[
            (stays(Stays::BuildUnknown), &format!("{short}: lower their memory, or make room there")),
            (to("srv_2"), &format!("{short}: they move to srv_2 first")),
            (
                moving("srv_2", MoveCause::Memory, 2048),
                "shop's previews are moving to srv_2, which has room for their 2048 MB: the deploy starts once they are \
                 there",
            ),
            (
                stays(Stays::OlderAgents(ids(&["srv_3"]))),
                "shop's previews need 2048 MB, and the only server with that much free, srv_3, has an agent from before \
                 an app could have its own memory: update that agent, lower the memory of shop's previews, or connect \
                 a server",
            ),
            (
                stays(Stays::NoOtherServer),
                "shop's previews need 2048 MB, which srv_1 has no room for, and no other server takes them: lower their \
                 memory, or connect a server",
            ),
        ],
        EnvTarget::Preview,
    );
}
