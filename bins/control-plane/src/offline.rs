//! The offline loop (decision 0074, `specs/tla/ServerOffline.tla`): every server looked at every half minute, on
//! every control plane that runs, with no lock between them, since the store decides who tells. A server that goes
//! offline or comes back is written once to its team's activity log (by the use case) and sent as an analytics event
//! (here).

use std::collections::BTreeMap;
use std::time::Duration;

use weft_application::{Offline, Told};
use weft_domain::Tell;
use weft_ports::Clock;

use crate::state::{AppState, Stores};

/// How often servers are looked at: an offline server is told within half a minute of its minute without a call.
pub const EVERY: Duration = Duration::from_secs(30);

/// The analytics events of a server going offline and coming back.
pub const SERVER_OFFLINE: &str = "server_offline";
pub const SERVER_BACK: &str = "server_back";

/// The offline use case over this control plane's stores.
pub type OfflineOf<'a, S> = Offline<'a, <S as Stores>::Servers, <S as Stores>::Activity, dyn Clock>;

impl<S: Stores> AppState<S> {
    pub fn offline(&self) -> OfflineOf<'_, S> {
        Offline { servers: &*self.servers, activity: &*self.activity, clock: &*self.clock }
    }
}

/// One look at every server: what each team was told, each also sent as an analytics event.
pub async fn look_at_every_server<S: Stores>(state: &AppState<S>) -> Result<Vec<Told>, String> {
    let told = state.offline().look().await.map_err(|e| e.to_string())?;
    for Told { server, tell, entry } in &told {
        let event = match tell {
            Tell::WentOffline => SERVER_OFFLINE,
            Tell::CameBack => SERVER_BACK,
        };
        state.capture(&entry.team, event, BTreeMap::from([("server".to_owned(), server.to_string())]));
    }
    Ok(told)
}

/// Looks at every server every `EVERY` until the process stops, saying in its log what it told.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        match look_at_every_server(&state).await {
            Ok(told) => {
                for Told { entry, .. } in told {
                    eprintln!("servers: {}: {}: {}", entry.team, entry.what, entry.why);
                }
            }
            Err(error) => eprintln!("servers: {error}"),
        }
    }
}
