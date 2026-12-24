//! The offline loop (decision 0074, `specs/tla/ServerOffline.tla`): every server looked at every half minute, on
//! every control plane that runs, with no lock between them, since the store decides who tells. A server that goes
//! offline or comes back is written once to its team's activity log (by the use case) and sent as an analytics event
//! (here). Its router is asked from outside, as the failover loop asks it, so the entry says what became of its apps.

use std::collections::BTreeMap;
use std::time::Duration;

use weft_adapter_fetch::HttpProbe;
use weft_application::{Looked, Offline, Told};
use weft_domain::{Activity, Tell};
use weft_ports::{Clock, UptimeProbe};

use crate::state::{AppState, Stores};

/// How often servers are looked at: an offline server is told within half a minute of its minute without a call.
pub const EVERY: Duration = Duration::from_secs(30);

/// The analytics events of a server going offline and coming back.
pub const SERVER_OFFLINE: &str = "server_offline";
pub const SERVER_BACK: &str = "server_back";

/// The offline use case over this control plane's stores, asking routers through `U`.
pub type OfflineOf<'a, S, U> =
    Offline<'a, <S as Stores>::Servers, <S as Stores>::Activity, U, dyn Clock, <S as Stores>::Rollouts>;

impl<S: Stores> AppState<S> {
    pub fn offline<'a, U: UptimeProbe>(&'a self, probe: &'a U) -> OfflineOf<'a, S, U> {
        Offline {
            servers: &*self.servers,
            activity: &*self.activity,
            probe,
            clock: &*self.clock,
            rollouts: &*self.rollouts,
        }
    }
}

/// One look at every server, asking an offline one's router through `probe`: what each team was told, each also
/// sent as an analytics event.
pub async fn look_at_every_server<S: Stores, U: UptimeProbe>(
    state: &AppState<S>,
    probe: &U,
) -> Result<Looked, String> {
    let offline = state.offline(probe);
    let looked = offline.look(|told| async move {
        announce(state, &told);
        told
    });
    let looked = looked.await.map_err(|e| e.to_string());
    let told = looked.as_ref().map(|looked| looked.told.as_slice()).unwrap_or_default();
    let offline: Vec<_> =
        told.iter().filter(|t| t.tell == Tell::WentOffline).map(|t| t.server.clone()).collect();
    // Whatever became of the look: an outage told by a failover, or by a look whose webhooks were lost, is queued too.
    crate::hooks::servers_offline(state, &offline).await;
    looked
}

fn announce<S: Stores>(state: &AppState<S>, Told { server, tell, entry }: &Told) {
    let event = match tell {
        Tell::WentOffline => SERVER_OFFLINE,
        Tell::CameBack => SERVER_BACK,
    };
    state.capture(&entry.team, event, BTreeMap::from([("server".to_owned(), server.to_string())]));
}

/// Looks at every server every `EVERY` until the process stops, asking routers through `probe` at their own
/// addresses, and saying in its log what it told.
pub async fn run<S: Stores>(state: AppState<S>, probe: HttpProbe) {
    loop {
        tokio::time::sleep(EVERY).await;
        match look_at_every_server(&state, &probe).await {
            Ok(looked) => {
                for Told { entry, .. } in looked.told {
                    say_told(&entry);
                }
                for error in looked.unfinished {
                    tracing::warn!(error, "a server's team is told of it on a later look");
                }
            }
            Err(error) => tracing::error!(error, "no server was looked at"),
        }
    }
}

/// Says what a server's team was told of it.
pub(crate) fn say_told(Activity { team, what, why, .. }: &Activity) {
    tracing::info!(%team, what, why, "a server's team was told of it");
}
