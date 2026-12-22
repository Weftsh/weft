//! How many connections the control plane's pool to its Postgres database opens at most
//! (`WEFT_DATABASE_MAX_CONNECTIONS`): 10 unless set, so a database shared with others, or reached through a
//! connection pooler with a small pool of its own, can be given fewer. Teams' locks are held on up to four more
//! (`weft_adapter_postgres`'s `locks`), so that what a lock's holder reads is never waiting for those who want it.

/// The pool's size when `WEFT_DATABASE_MAX_CONNECTIONS` is unset or empty.
pub const DEFAULT_MAX_CONNECTIONS: u32 = 10;

/// The fewest connections the pool may have: the change feed `LISTEN`s on `weft_changes` on one connection of
/// the pool for the life of the process (`weft_adapter_postgres`'s change feed), so a pool of one would leave
/// every query waiting for a connection that never comes back.
pub const MIN_MAX_CONNECTIONS: u32 = 2;

/// Reads `WEFT_DATABASE_MAX_CONNECTIONS`: [`DEFAULT_MAX_CONNECTIONS`] when unset or empty, else a whole number of
/// at least [`MIN_MAX_CONNECTIONS`]; anything else is refused, saying why.
pub fn max_connections(get: impl Fn(&str) -> Option<String>) -> Result<u32, String> {
    let Some(text) =
        get("WEFT_DATABASE_MAX_CONNECTIONS").map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
    else {
        return Ok(DEFAULT_MAX_CONNECTIONS);
    };
    let connections: u32 = text.parse().map_err(|_| {
        format!(
            "WEFT_DATABASE_MAX_CONNECTIONS must be a whole number of connections, {MIN_MAX_CONNECTIONS} or more, \
             not `{text}`"
        )
    })?;
    if connections < MIN_MAX_CONNECTIONS {
        return Err(format!(
            "WEFT_DATABASE_MAX_CONNECTIONS is {connections}: it must be {MIN_MAX_CONNECTIONS} or more, because \
             listening for changes on `weft_changes` holds one connection of the pool for as long as the control \
             plane runs"
        ));
    }
    Ok(connections)
}

/// Connects the stores to the database at `url`, with a pool of at most what `WEFT_DATABASE_MAX_CONNECTIONS`
/// says, read through `get`; or why it cannot, naming the setting at fault.
pub async fn connect(
    url: &str,
    get: impl Fn(&str) -> Option<String>,
) -> anyhow::Result<weft_adapter_postgres::PgStores> {
    let max_connections = max_connections(get).map_err(anyhow::Error::msg)?;
    weft_adapter_postgres::PgStores::connect_with_max_connections(url, max_connections)
        .await
        .map_err(|e| anyhow::anyhow!("WEFT_DATABASE_URL: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(value: Option<&str>) -> Result<u32, String> {
        max_connections(|key| {
            (key == "WEFT_DATABASE_MAX_CONNECTIONS").then(|| value.map(str::to_owned)).flatten()
        })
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
        assert_eq!(read(Some(" 2 ")), Ok(2));
        assert_eq!(read(Some("40")), Ok(40));
    }

    #[test]
    fn refuses_a_pool_too_small_to_listen_and_answer() {
        for value in ["0", "1"] {
            let error = read(Some(value)).unwrap_err();
            assert!(
                error.starts_with(&format!("WEFT_DATABASE_MAX_CONNECTIONS is {value}: it must be 2 or more"))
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
                    "WEFT_DATABASE_MAX_CONNECTIONS must be a whole number of connections, 2 or more, not `{value}`"
                )
            );
        }
    }
}
