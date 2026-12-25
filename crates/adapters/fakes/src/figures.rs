//! Which deploy has the say over each app's memory (decision 0257), kept beside the placements in `MemoryServers` and
//! changed under the same locks, as one transaction would.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{AppMemory, AppSay, Handed, NotHanded, ProjectId, Wants, hand};
use weft_ports::{FigureStore, ServerStoreError};

use crate::lock;
use crate::room::taken;
use crate::servers::MemoryServers;

/// By project and environment, as the placements are.
pub(crate) type Says = Mutex<BTreeMap<(ProjectId, &'static str), AppSay>>;

impl FigureStore for MemoryServers {
    async fn hand_memory(&self, wants: &Wants) -> Result<Result<u64, NotHanded>, ServerStoreError> {
        let servers = lock(&self.0);
        let mut placements = lock(&self.2);
        let (moves, spreads, mut says) = (lock(&self.3), lock(&self.7), lock(&self.18));
        let key = (wants.project.clone(), wants.environment.as_str());
        let asks = servers.get(&wants.server);
        let promised = taken(&wants.server, &placements, &moves, &spreads);
        let app = placements.get(&key).map(|placed| AppMemory {
            placed_on: placed.server.clone(),
            aside_mb: placed.memory_mb,
            moving_to: moves.values().find(|m| m.phase.holds_room() && m.of(placed)).map(|m| m.to.clone()),
            say: says.get(&key).map(|app| app.say.clone()),
            takes_memory: asks.is_some_and(|server| server.takes_memory),
            free_mb: asks.and_then(|server| server.memory_mb).map(|all| all.saturating_sub(promised)),
        });
        let Handed { memory_mb, write } = match hand(wants, app.as_ref()) {
            Ok(handed) => handed,
            Err(why) => return Ok(Err(why)),
        };
        if let (Some((aside_mb, say)), Some(placed)) = (write, placements.get_mut(&key)) {
            placed.memory_mb = aside_mb;
            let (project, environment) = (wants.project.clone(), wants.environment);
            says.insert(key, AppSay { project, environment, say });
        }
        Ok(Ok(memory_mb))
    }

    async fn says_of(&self, projects: &[ProjectId]) -> Result<Vec<AppSay>, ServerStoreError> {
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
            store.hand_memory(&wants).await.unwrap().unwrap();
            assert_eq!(store.says_of(std::slice::from_ref(&shop)).await.unwrap().len(), 1);
            store.forget_project(&shop);
            assert_eq!(store.says_of(std::slice::from_ref(&shop)).await.unwrap(), []);
            assert_eq!(store.hand_memory(&wants).await.unwrap(), Err(NotHanded::NotThere));
        });
    }
}
