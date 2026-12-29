//! Which deploy has the say over each app's memory (decision 0257), kept beside the placements in `MemoryServers` and
//! changed under the same locks, as one transaction would.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::Ordering;

use weft_domain::{
    AppMemory, AppSay, EnvTarget, Handed, Move, MoveId, NotHanded, Placement, ProjectId, RevisionId, Wants,
    hand,
};
use weft_ports::{FigureStore, ServerStoreError, Word, WordOfSpread};

use crate::room::taken;
use crate::servers::MemoryServers;
use crate::spreads::{counting, take};
use crate::{MemoryActivity, lock};

/// By project and environment, as the placements are.
pub(crate) type Says = Mutex<BTreeMap<(ProjectId, &'static str), AppSay>>;

/// The activity log that the same store keeps. It is no part of what the servers are, so it is not shown with them.
#[derive(Default)]
pub(crate) struct LogBeside(pub(crate) MemoryActivity);

impl std::fmt::Debug for LogBeside {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the activity log")
    }
}

/// The projects whose apps' say or move does not read back, and whether nothing answers a deploy that is handed out.
#[derive(Debug, Default)]
pub(crate) struct Unread(Mutex<(BTreeSet<ProjectId>, bool)>);

/// The move of `app` that holds room.
fn holding<'a>(moves: &'a BTreeMap<MoveId, Move>, app: &Placement) -> Option<&'a Move> {
    moves.values().find(|m| m.phase.holds_room() && m.of(app))
}

impl MemoryServers {
    /// Makes every later `settle_memory` fail (`true`), or work again (`false`).
    pub fn fail_settling(&self, failing: bool) {
        self.19.store(failing, Ordering::SeqCst);
    }

    /// Who has the say over the apps of `project`, or their move, does not read back from now on (`true`), or does again.
    pub fn unread_figures(&self, project: &ProjectId, unread: bool) {
        let rows = &mut lock(&self.23.0).0;
        if unread {
            rows.insert(project.clone())
        } else {
            rows.remove(project)
        };
    }

    /// Makes every later `hand_memory` fail (`true`), or work again (`false`).
    pub fn fail_handing(&self, failing: bool) {
        lock(&self.23.0).1 = failing;
    }

    /// Servers whose store keeps `activity` too, as Postgres does: what the team is told of their spreads is in it.
    pub fn beside(activity: &MemoryActivity) -> Self {
        Self { 21: LogBeside(activity.clone()), ..Self::default() }
    }

    /// How often who has the say was read, for however many projects at once.
    pub fn says_reads(&self) -> usize {
        self.20.so_far()
    }

    /// What the deploy `live` changes of what is set aside for the app of `key` and its spreads, and does so if told to.
    fn settled(&self, key: &(ProjectId, &'static str), live: &RevisionId, change: bool) -> bool {
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        let (moves, mut spreads, says) = (lock(&self.3), lock(&self.7), lock(&self.18));
        let its = counting(&spreads, key, &servers, |_| 0);
        let Some(placed) = placements.get_mut(key) else { return false };
        let app = AppMemory {
            placed_on: placed.server.clone(),
            aside_mb: placed.memory_mb,
            moving_to: holding(&moves, placed).map(|m| m.to.clone()),
            booked_mb: holding(&moves, placed).and_then(Move::booked_for_memory),
            say: says.get(key).map(|app| app.say.clone()),
            takes_memory: false,
            free_mb: None,
        };
        let settled = app.settled(live, &its);
        if let Some((aside_mb, steps)) = settled.as_ref().filter(|_| change) {
            placed.memory_mb = *aside_mb;
            take(&mut spreads, &key.0, steps);
        }
        settled.is_some()
    }
}

impl FigureStore for MemoryServers {
    async fn hand_memory(
        &self,
        wants: &Wants,
        word: WordOfSpread<'_>,
    ) -> Result<Result<Handed, NotHanded>, ServerStoreError> {
        let (unread, failing) = lock(&self.23.0).clone();
        if failing {
            return Err(ServerStoreError::Unavailable("the connection was lost".to_owned()));
        }
        if unread.contains(&wants.project) {
            return Ok(Err(NotHanded::Unread));
        }
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        let (moves, mut spreads, mut says) = (lock(&self.3), lock(&self.7), lock(&self.18));
        let services = lock(&self.25);
        let key = (wants.project.clone(), wants.environment.as_str());
        let asks = servers.get(&wants.server);
        let promised = taken(&wants.server, &placements, &moves, &spreads, &services);
        let app = placements.get(&key).map(|placed| AppMemory {
            placed_on: placed.server.clone(),
            aside_mb: placed.memory_mb,
            moving_to: holding(&moves, placed).map(|m| m.to.clone()),
            booked_mb: holding(&moves, placed).and_then(Move::booked_for_memory),
            say: says.get(&key).map(|app| app.say.clone()),
            takes_memory: asks.is_some_and(|server| server.takes_memory),
            free_mb: asks.and_then(|server| server.memory_mb).map(|all| all.saturating_sub(promised)),
        });
        let its =
            counting(&spreads, &key, &servers, |on| taken(on, &placements, &moves, &spreads, &services));
        let handed = match hand(wants, app.as_ref(), &its) {
            Ok(handed) => handed,
            Err(why) => return Ok(Err(why)),
        };
        if let (Some((aside_mb, say)), Some(placed)) = (&handed.write, placements.get_mut(&key)) {
            let words: Vec<Word> = handed.spreads.iter().filter_map(word).collect();
            self.21.0.say_all(&words).map_err(ServerStoreError::Unavailable)?;
            placed.memory_mb = *aside_mb;
            take(&mut spreads, &wants.project, &handed.spreads);
            let (project, environment, say) = (wants.project.clone(), wants.environment, say.clone());
            says.insert(key, AppSay { project, environment, say });
        }
        Ok(Ok(handed))
    }

    async fn settle_memory(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
        live: &RevisionId,
    ) -> Result<bool, ServerStoreError> {
        if self.19.load(Ordering::SeqCst) {
            return Err(ServerStoreError::Unavailable("no figure can be settled".to_owned()));
        }
        Ok(self.settled(&(project.clone(), environment.as_str()), live, true))
    }

    async fn figures_owed(&self) -> Result<Vec<AppSay>, ServerStoreError> {
        let says: Vec<_> = lock(&self.18).iter().map(|(key, app)| (key.clone(), app.clone())).collect();
        let owed = says.into_iter().filter(|(key, app)| self.settled(key, &app.say.deploy, false));
        Ok(owed.map(|(_, app)| app).collect())
    }

    async fn says_of(&self, projects: &[ProjectId]) -> Result<Vec<AppSay>, ServerStoreError> {
        self.20.one_more();
        Ok(lock(&self.18).values().filter(|app| projects.contains(&app.project)).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use weft_domain::{
        AgentReport, EnvTarget, MemoryFigure, MemoryFigures, RevisionId, ServerId, TeamId, Timestamp,
    };
    use weft_ports::ServerStore;
    use weft_testkit::gone_projects;

    use super::*;

    fn in_one_store() -> ((MemoryServers, MemoryActivity), ()) {
        let activity = MemoryActivity::default();
        ((MemoryServers::beside(&activity), activity), ())
    }

    weft_testkit::tells_of_spreads_contract!(in_one_store());

    #[test]
    fn a_deleted_project_leaves_nobody_with_the_say() {
        weft_testkit::block_on(async {
            let store = MemoryServers::default();
            let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(4096)) };
            let at = Timestamp::from_millis(5);
            store.seen(&ServerId::parse("srv_1").unwrap(), &TeamId::first(), &report, at).await.unwrap();
            let shop = ProjectId::parse("prj_shop").unwrap();
            let placed = store.place(gone_projects::placement(&shop)).await.unwrap().unwrap();
            let previews = MemoryFigure::DEFAULT;
            let wants = Wants {
                project: shop.clone(),
                environment: EnvTarget::Production,
                server: placed.server,
                deploy: RevisionId::parse("rev_1").unwrap(),
                made_at: at,
                figures: MemoryFigures { previews, production: MemoryFigure::parse("128").unwrap() },
            };
            store.hand_memory(&wants, &|_| None).await.unwrap().unwrap();
            assert_eq!(store.says_of(std::slice::from_ref(&shop)).await.unwrap().len(), 1);
            store.forget_project(&shop);
            assert_eq!(store.says_of(std::slice::from_ref(&shop)).await.unwrap(), []);
            assert_eq!(store.hand_memory(&wants, &|_| None).await.unwrap(), Err(NotHanded::NotThere));
        });
    }
}
