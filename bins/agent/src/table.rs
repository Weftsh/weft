//! The routing table this server has, and when it is read (decision 0043): at the start of every turn, unless the claim
//! before said that it is still the one, and beside a job (`claimed`).

use std::sync::PoisonError;

use weft_contracts::{ApiError, ErrorCode, RoutingTable};

use crate::{Agent, edge, unread};

impl Agent {
    /// `sync` with the table this server has, which its last claim was held with until the hold ran out: the control
    /// plane compared the two, and the next claim says which one it has again (decision 0043).
    pub(crate) fn sync_as_it_stands(&self) -> Result<(), ApiError> {
        let written = {
            let _held = self.etag.lock().unwrap_or_else(PoisonError::into_inner);
            self.asked_routes().map(|asked| self.write_routes(&asked, false).map(|()| asked))
        };
        self.keep_to(written.unwrap_or_else(|| self.refresh_routes(false)))
    }

    /// Writes the control plane's routing table to `<data>/routes.json` for the router, as far as this server can
    /// serve it (`unbuilt`), atomically, so the router never reads half a file. If the control plane cannot be
    /// reached, the last table stays, and the router keeps serving it. `working` says a job runs meanwhile.
    pub(crate) fn refresh_routes(&self, working: bool) -> Result<RoutingTable, ApiError> {
        let mut held = self.etag.lock().unwrap_or_else(PoisonError::into_inner);
        let (asked, etag) = self.client.routes().map_err(unread::said)?;
        let asked = unread::known(asked, || self.asked_routes());
        self.write_routes(&asked, working)?;
        *held = etag;
        Ok(asked)
    }

    /// Writes `asked` for the router, as `refresh_routes` says. Its caller holds `etag`.
    fn write_routes(&self, asked: &RoutingTable, working: bool) -> Result<(), ApiError> {
        let table = self.take_routes(asked, working);
        let written = std::fs::create_dir_all(&self.config.data_dir).and_then(|()| {
            let json = serde_json::to_vec_pretty(&table).map_err(std::io::Error::other)?;
            let temp = self.config.data_dir.join(".routes.json.tmp");
            std::fs::write(&temp, json)?;
            std::fs::rename(&temp, self.config.data_dir.join("routes.json"))
        });
        // Not Internal: a full disk is no reason to ask for a release, which it could not hold either (`unread`).
        written
            .map_err(|e| ApiError::new(ErrorCode::Unavailable, format!("cannot write routes.json: {e}")))?;
        edge::write_addresses(&self.config.data_dir, asked.edge.as_ref());
        Ok(())
    }
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;
