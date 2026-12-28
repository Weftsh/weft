//! How many connections the control plane opens to its Postgres database at most, in all
//! (`WEFT_DATABASE_MAX_CONNECTIONS`): 10 unless set, so a database shared with others, or reached through a
//! connection pooler with a small pool of its own, can be given fewer. What each use may take of them is
//! `weft_adapter_postgres`'s `Shares` (decision 0244).

use std::sync::Arc;

use weft_adapter_postgres::{PgStores, Shares};

use crate::analytics_id::AnalyticsKey;
use crate::claim_places::ClaimPlaces;
use crate::edge::EdgePlaces;
use crate::errors::TroubleOf;
use crate::loop_places::Places;

/// Reads `WEFT_DATABASE_MAX_CONNECTIONS`: ten when unset or empty, else a whole number of at least
/// [`Shares::FEWEST`]; anything else is refused, saying why.
pub fn max_connections(get: impl Fn(&str) -> Option<String>) -> Result<Shares, String> {
    let fewest = Shares::FEWEST;
    let Some(text) =
        get("WEFT_DATABASE_MAX_CONNECTIONS").map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
    else {
        return Ok(Shares::default());
    };
    let connections: u32 = text.parse().map_err(|_| {
        format!(
            "WEFT_DATABASE_MAX_CONNECTIONS must be a whole number of connections, {fewest} or more, not `{text}`"
        )
    })?;
    Shares::of(connections).ok_or_else(|| {
        format!(
            "WEFT_DATABASE_MAX_CONNECTIONS is {connections}: it must be {fewest} or more, because it counts every \
             connection the control plane opens. One listens for changes on `weft_changes` for as long as it runs, \
             up to three hold teams' locks, and one has to be left to answer with"
        )
    })
}

/// What the rest of the control plane is to know of its database (decision 0244).
#[derive(Clone, Default)]
pub(crate) struct Database {
    /// How many teams' edges are looked at at once, by the locks this control plane may hold.
    pub(crate) edge_places: EdgePlaces,
    /// How many connections the minute's uptime checks may have at once, by how many there may be.
    pub(crate) uptime_places: Places,
    /// How many the loops that work for many teams side by side may have at once, all of them together (decision 1288).
    pub(crate) loop_places: Places,
    /// How many agents' claims and reports may have at once, all of them together.
    pub(crate) claim_places: ClaimPlaces,
    /// Which kind of failure a store's error is, by its words; `None` with everything in memory.
    pub(crate) trouble: Option<TroubleOf>,
    /// The key kept in it that teams' ids in product analytics are made with (decision 0028); without a database, or with
    /// nothing sent, one that lives as long as this process.
    pub(crate) analytics_key: AnalyticsKey,
}

impl Database {
    /// By the share of the connections `stores` was given, and by what it knows of its failures.
    pub(crate) fn of(stores: &PgStores, analytics_key: AnalyticsKey) -> Self {
        let edge_places = EdgePlaces::among(stores.shares().locks());
        let [uptime_places, loop_places] = [(); 2].map(|()| Places::among(stores.shares().all()));
        let claim_places = ClaimPlaces::among(stores.shares(), &loop_places);
        let stores = stores.clone();
        let trouble: Option<TroubleOf> = Some(Arc::new(move |said| stores.trouble(said)));
        Self { edge_places, uptime_places, loop_places, claim_places, trouble, analytics_key }
    }
}

/// Connects the stores to the database at `url`, over at most as many connections as `WEFT_DATABASE_MAX_CONNECTIONS`
/// says, read through `get`; or why it cannot, naming the setting at fault. From then on, those that nobody uses prepare
/// what a deploy waits for (decision 0268).
pub async fn connect(url: &str, get: impl Fn(&str) -> Option<String>) -> anyhow::Result<PgStores> {
    let shares = max_connections(get).map_err(anyhow::Error::msg)?;
    let stores = PgStores::connect_sharing(url, shares).await;
    stores.map(PgStores::prepares_at_rest).map_err(|e| anyhow::anyhow!("WEFT_DATABASE_URL: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(value: Option<&str>) -> Result<u32, String> {
        let shares = max_connections(|key| {
            (key == "WEFT_DATABASE_MAX_CONNECTIONS").then(|| value.map(str::to_owned)).flatten()
        });
        shares.map(Shares::all)
    }

    #[test]
    fn opens_ten_connections_at_most_by_default() {
        assert_eq!(read(None), Ok(10));
        assert_eq!(read(Some("")), Ok(10));
        assert_eq!(read(Some("   ")), Ok(10));
    }

    #[test]
    fn opens_as_many_as_the_operator_names() {
        assert_eq!(read(Some("6")), Ok(6));
        assert_eq!(read(Some(" 5 ")), Ok(5));
        assert_eq!(read(Some("40")), Ok(40));
    }

    #[test]
    fn refuses_too_few_to_listen_hold_locks_and_answer() {
        for value in ["0", "1", "4"] {
            let error = read(Some(value)).unwrap_err();
            assert!(
                error.starts_with(&format!("WEFT_DATABASE_MAX_CONNECTIONS is {value}: it must be 5 or more"))
            );
            assert!(error.contains("weft_changes"), "{error}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_whole_number_of_connections() {
        for value in ["-1", "six", "6.5", "4294967296"] {
            let error = read(Some(value)).unwrap_err();
            assert_eq!(
                error,
                format!(
                    "WEFT_DATABASE_MAX_CONNECTIONS must be a whole number of connections, 5 or more, not `{value}`"
                )
            );
        }
    }
}
