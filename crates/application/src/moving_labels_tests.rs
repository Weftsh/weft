//! A person changes what a server takes between the look that chose it and the booking (`Label` between `Decide` and
//! `Apply` in `specs/tla/Autoscaler.tla`): nothing is booked onto it, and the next look chooses again.

use weft_domain::ServerLabel;

use super::*;

/// Hands out ids as `SequentialIds` does. A move's id is asked for once its target is chosen and before it is booked,
/// and there srv_2 is labelled for previews alone.
struct LabelledMeanwhile<'a>(&'a World);

impl Ids for LabelledMeanwhile<'_> {
    fn next(&self, prefix: &str) -> String {
        let previews = ServerLabel::parse_set("preview").unwrap();
        assert!(block_on(self.0.servers.label(&self.0.team, &server("srv_2"), previews)).unwrap());
        self.0.ids.next(prefix)
    }
}

/// `world`'s moves, with srv_2 labelled for previews alone just before one is booked.
fn labelled_meanwhile<'a>(
    world: &'a World,
    ids: &'a LabelledMeanwhile<'a>,
) -> Moving<
    'a,
    MemoryServers,
    MemoryProjects,
    MemoryActivity,
    MemoryDomains,
    LabelledMeanwhile<'a>,
    ManualClock,
> {
    Moving {
        team: &world.team,
        servers: &world.servers,
        projects: &world.projects,
        activity: &world.activity,
        domains: &world.domains,
        published: false,
        ids,
        clock: &world.clock,
    }
}

#[test]
fn a_drain_books_nothing_onto_a_server_labelled_otherwise_meanwhile_and_chooses_again() {
    let world = pool();
    let ids = LabelledMeanwhile(&world);
    let drained =
        block_on(labelled_meanwhile(&world, &ids).drain("srv_1", "octocat", &world.builds())).unwrap();
    assert_eq!(
        (drained.apps, drained.moving),
        (2, None),
        "srv_2 had the most room, and takes no production now"
    );
    assert_eq!(world.standing("srv_1"), Standing::Draining, "the drain goes on");
    assert!(world.step(), "the next look");
    let moving = block_on(world.servers.moving()).unwrap();
    let booked: Vec<_> = moving.iter().map(|m| (m.project.as_str(), m.to.as_str())).collect();
    assert_eq!(booked, [("docs", "srv_3")]);
}

#[test]
fn a_relief_books_nothing_onto_a_server_labelled_otherwise_meanwhile() {
    let world = pool();
    let (ids, docs) = (LabelledMeanwhile(&world), ProjectId::parse("docs").unwrap());
    let (from, to) = (server("srv_1"), server("srv_2"));
    let moving = labelled_meanwhile(&world, &ids);
    let booked =
        block_on(moving.relieve(&from, &to, &docs, EnvTarget::Production, &world.builds(), "")).unwrap();
    assert_eq!(booked, None);
    assert_eq!(world.log(), [""; 0]);
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
}
