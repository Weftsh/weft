//! What waits for a server, by how much memory one that Weft made would have (decision 1678), and by the room on one that
//! is being drained.

use proptest::prelude::*;
use weft_domain::autoscale::decide;
use weft_domain::{HoldReason, Move, MovePhase, Scaling, ScalingPolicy};

use super::*;
use crate::moving_for_memory::move_for_memory;

/// How much memory waits for a server of `new_server_mb` where `jobs` do, of `projects`, and shop's production with
/// `stranded_mb` on a failed server; no other server has room.
fn waits_mb(jobs: &[Job], projects: &[Project], stranded_mb: Option<u64>, new_server_mb: Option<u64>) -> u64 {
    let records = [record("srv_dead", 8192, &["prod"], 60_000), record("srv_a", 100, &["prod"], 0)];
    let stranded: Vec<Placement> = stranded_mb.map(|mb| shop_on("srv_dead", mb)).into_iter().collect();
    let whereabouts = Whereabouts { placements: stranded.clone(), ..Whereabouts::default() };
    let waiting = Waiting { jobs, projects, stranded: &stranded, grown: None, new_server_mb };
    pool_of(LIMIT, &[], &records, &whereabouts, None, waiting, NOW).waiting_mb
}

#[test]
fn a_new_app_waits_for_a_server_only_where_one_would_hold_its_figure() {
    let projects = [project_with("new1", "2048")];
    for (new_server_mb, waiting_mb, why) in [
        (Some(2047), 0, "one megabyte too little"),
        (Some(2048), 2048, "exactly its figure"),
        (Some(4096), 2048, "more than its figure"),
        (None, 2048, "nobody knows how large it would be"),
    ] {
        assert_eq!(waits_mb(&new_productions(1), &projects, None, new_server_mb), waiting_mb, "{why}");
    }
}

/// The failover starts it with less rather than not at all, on a new server too.
#[test]
fn a_failed_servers_app_waits_with_what_it_would_get_on_a_new_server() {
    for (new_server_mb, waiting_mb, why) in [
        (Some(2048), 2048, "all it had"),
        (Some(2047), 512, "what every production gets"),
        (Some(512), 512, "exactly that"),
        (Some(511), 0, "not even that"),
        (None, 2048, "nobody knows how large it would be"),
    ] {
        assert_eq!(waits_mb(&[], &[], Some(2048), new_server_mb), waiting_mb, "{why}");
    }
}

#[test]
fn of_two_new_apps_only_the_one_a_new_server_would_hold_waits() {
    let projects = [project_with("new1", "8192"), project_with("new2", "1024")];
    assert_eq!(waits_mb(&new_productions(2), &projects, None, Some(3584)), 1024);
    assert_eq!(waits_mb(&new_productions(2), &projects, None, None), 8192 + 1024);
}

/// Weft made srv_big, whose agent takes figures. It is being drained, still runs blog, and has `free_mb` beside that.
/// srv_a, the team's own, has 1024 MB free. A server Weft made now would have 3584.
struct Leaving {
    big: ServerRecord,
    /// Others that are being drained, each still running an app of 512 MB.
    others: Vec<ServerRecord>,
    made: Vec<CloudServer>,
    moving: Vec<Move>,
}

impl Leaving {
    fn with(free_mb: u64) -> Self {
        let big = record("srv_big", 512 + free_mb, &["prod"], 0);
        let made = CloudServer {
            id: big.id.clone(),
            team: TeamId::first(),
            kind: CloudKind::Hetzner,
            machine: weft_domain::MachineId::parse("1").ok(),
            region: "fsn1".to_owned(),
            created_at: Timestamp::from_millis(0),
            size: None,
            price: None,
        };
        let big = ServerRecord { standing: Standing::Draining, takes_memory: true, ..big };
        Self { big, others: Vec::new(), made: vec![made], moving: Vec::new() }
    }

    /// Beside another one that Weft made and is draining, which has `free_mb` beside its app.
    fn beside(mut self, id: &str, free_mb: u64) -> Self {
        let other = ServerRecord { memory_mb: Some(512 + free_mb), ..self.big.clone() };
        let other = ServerRecord { id: ServerId::parse(id).unwrap(), ..other };
        self.made.push(CloudServer { id: other.id.clone(), ..self.made[0].clone() });
        self.others.push(other);
        self
    }

    /// The pool where `waiting` waits, besides what a new server would have.
    fn pool(&self, own_mb: u64, waiting: Waiting<'_>) -> Pool {
        let own = ServerRecord { takes_memory: true, ..record("srv_a", own_mb, &["prod"], 0) };
        let dead = record("srv_dead", 8192, &["prod"], 60_000);
        let blog = Placement { project: ProjectId::parse("blog").unwrap(), ..shop_on("srv_big", 512) };
        let theirs = self.others.iter().enumerate().map(|(n, other)| Placement {
            project: ProjectId::parse(&format!("other{n}")).unwrap(),
            ..shop_on(other.id.as_str(), 512)
        });
        let placements = waiting.stranded.iter().cloned().chain([blog]).chain(theirs).collect();
        let whereabouts = Whereabouts { placements, moving: self.moving.clone(), ..Whereabouts::default() };
        let records = [&[own, dead, self.big.clone()], self.others.as_slice()].concat();
        pool_of(LIMIT, &self.made, &records, &whereabouts, None, waiting, NOW)
    }

    /// The same where the productions of `figures` wait, and what the autoscaler does.
    fn decided(&self, figures: &[&str]) -> (u64, Scaling) {
        let jobs = new_productions(figures.len());
        let named = |(n, figure): (usize, &&str)| project_with(&format!("new{}", n + 1), figure);
        let projects: Vec<Project> = figures.iter().enumerate().map(named).collect();
        let new_server_mb = Some(3584);
        let waiting = Waiting { jobs: &jobs, projects: &projects, new_server_mb, ..Waiting::default() };
        let pool = self.pool(1024, waiting);
        (pool.waiting_mb, decide(&ScalingPolicy::default(), &pool, None, NOW))
    }
}

/// None is added for it, and the only server that could hold it is not emptied and destroyed.
#[test]
fn a_server_being_drained_is_kept_for_an_app_only_it_has_room_for() {
    let kept = Scaling::Undrain(ServerId::parse("srv_big").unwrap());
    assert_eq!(Leaving::with(8192).decided(&["8192"]), (8192, kept.clone()));
    let older =
        Leaving { big: ServerRecord { takes_memory: false, ..Leaving::with(512).big }, ..Leaving::with(512) };
    assert_eq!(older.decided(&["8192"]), (512, kept), "an agent from before figures gives it 512");
}

/// Two that Weft made are being drained. The one with the lower id would come back for nothing, and the other be emptied.
#[test]
fn of_two_servers_being_drained_the_one_with_room_for_the_app_is_kept() {
    let kept = Scaling::Undrain(ServerId::parse("srv_big").unwrap());
    for small in ["srv_a_small", "srv_small"] {
        let two = Leaving::with(8192).beside(small, 100);
        assert_eq!(two.decided(&["8192"]), (8192, kept.clone()), "beside {small}");
    }
}

#[test]
fn a_server_being_drained_that_would_not_take_the_app_is_not_kept_for_it() {
    type Differs = (&'static str, fn(&mut Leaving));
    let differs: [Differs; 5] = [
        ("Weft did not make it", |it| it.made.clear()),
        ("one megabyte too little is free", |it| it.big.memory_mb = Some(512 + 8191)),
        ("a booked move holds some of it", |it| {
            let (id, to) = (weft_domain::MoveId::parse("mov_1").unwrap(), (it.big.id.clone(), 128));
            let booked = move_for_memory(id, &TeamId::first(), &shop_on("srv_a", 128), to, NOW);
            it.moving.push(Move { phase: MovePhase::Booked, ..booked });
        }),
        ("it takes previews only", |it| it.big.labels = record("srv", 0, &["preview"], 0).labels),
        ("it is offline", |it| it.big.last_seen = Timestamp::from_millis(NOW.as_millis() - 60_000)),
    ];
    for (case, change) in differs {
        let mut leaving = Leaving::with(8192);
        change(&mut leaving);
        let (waiting_mb, decision) = leaving.decided(&["8192"]);
        assert_eq!(waiting_mb, 0, "{case}");
        assert!(
            matches!(decision, Scaling::Hold(HoldReason::Steady | HoldReason::Moving)),
            "{case}: {decision:?}"
        );
    }
}

#[test]
fn of_two_apps_only_a_server_being_drained_could_hold_those_it_has_room_for_wait() {
    assert_eq!(Leaving::with(9000).decided(&["8192", "8192"]).0, 8192);
    assert_eq!(Leaving::with(16384).decided(&["8192", "8192"]).0, 16384);
    assert_eq!(
        Leaving::with(8192).decided(&["8192", "2048"]).0,
        8192 + 2048,
        "a new one would hold the second"
    );
}

/// As the failover would start it there, were it kept.
#[test]
fn a_failed_servers_app_waits_with_what_it_would_get_on_a_server_being_drained() {
    let stranded = [shop_on("srv_dead", 2048)];
    for (free_mb, waiting_mb) in [(2048, 2048), (2047, 512), (512, 512), (511, 0)] {
        let waiting = Waiting { stranded: &stranded, new_server_mb: Some(400), ..Waiting::default() };
        assert_eq!(Leaving::with(free_mb).pool(100, waiting).waiting_mb, waiting_mb, "{free_mb} MB free");
    }
}

proptest! {
    /// Whatever the sizes: an app without room counts where a new server would hold it, or one being drained that Weft may
    /// remove, and nowhere else.
    #[test]
    fn an_app_counts_exactly_where_a_new_server_or_one_being_drained_could_hold_it(
        figure in 128_u64..1200,
        free_mb in 0_u64..1200,
        new_server_mb in proptest::option::of(0_u64..1200),
        ours in any::<bool>(),
        takes_memory in any::<bool>(),
    ) {
        let mut leaving = Leaving::with(free_mb);
        leaving.big.takes_memory = takes_memory;
        if !ours {
            leaving.made.clear();
        }
        let projects = [project_with("new1", &figure.to_string())];
        let jobs = new_productions(1);
        let waiting = Waiting { jobs: &jobs, projects: &projects, new_server_mb, ..Waiting::default() };
        let there = if takes_memory { figure } else { 512 };
        let expected = if new_server_mb.is_none_or(|mb| mb >= figure) {
            figure
        } else if ours && free_mb >= there {
            there
        } else {
            0
        };
        prop_assert_eq!(leaving.pool(100, waiting).waiting_mb, expected);
    }

    /// Whatever the sizes and whichever id is the lower: the one that is kept has room for the app that waits for it.
    #[test]
    fn of_servers_being_drained_one_that_could_hold_the_app_is_kept(
        figure in 4096_u64..9000,
        free_mb in 0_u64..12_000,
        others_free_mb in 0_u64..12_000,
        lower in any::<bool>(),
    ) {
        let other = if lower { "srv_a_other" } else { "srv_other" };
        let (waiting_mb, decision) = Leaving::with(free_mb).beside(other, others_free_mb).decided(&[&figure.to_string()]);
        match decision {
            Scaling::Undrain(id) => {
                let free = if id.as_str() == other { others_free_mb } else { free_mb };
                prop_assert!(free >= figure, "kept {} with {} MB free", id, free);
            }
            _ => prop_assert_eq!(waiting_mb, 0),
        }
    }
}
