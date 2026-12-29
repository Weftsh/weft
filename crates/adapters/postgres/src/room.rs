//! The room on a server, as a placement, a booking, a spread, a failover and a new marketplace service judge it, each in the
//! transaction that holds the pool's lock (`crate::pool`, `RoomOn` in `specs/tla/Moves.tla`): one sum, so none gives away what another counts
//! as taken.

use weft_domain::ServerId;
use weft_ports::ServerStoreError;

use crate::pool::megabytes;
use crate::servers::unavailable;

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

/// The megabytes the marketplace services on the server a query names `$server` hold.
macro_rules! services_hold {
    ($server:literal) => {
        concat!("(SELECT COALESCE(SUM(memory_mb), 0) FROM marketplace_services WHERE server = ", $server, ")")
    };
}
pub(crate) use services_hold;

/// The megabytes taken on the server a query names `$server`: by the apps placed on it, the moves that hold room on it,
/// the marketplace services on it and the spreads on it, those `$but` leaves out aside.
macro_rules! taken {
    ($server:literal) => {
        crate::room::taken!($server, "")
    };
    ($server:literal, $but:literal) => {
        concat!(
            "((SELECT COALESCE(SUM(memory_mb), 0) FROM placements WHERE server = ",
            $server,
            ") + (SELECT COALESCE(SUM(memory_mb), 0) FROM moves WHERE to_server = ",
            $server,
            " AND ",
            crate::moves::holds_room!(),
            ") + ",
            crate::room::services_hold!($server),
            " + (SELECT COALESCE(SUM(memory_mb), 0) FROM spreads WHERE server = ",
            $server,
            $but,
            "))"
        )
    };
}
pub(crate) use taken;

/// Whether `server` has room for `memory_mb` more: any room while its agent has not said its memory, or never called.
pub(crate) async fn has_room(
    tx: &mut Tx,
    server: &ServerId,
    memory_mb: u64,
) -> Result<bool, ServerStoreError> {
    sqlx::query_scalar(concat!(
        "SELECT NOT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND memory_mb < $2 + ",
        taken!("$1"),
        ")"
    ))
    .bind(server.as_str())
    .bind(megabytes(memory_mb))
    .fetch_one(&mut **tx)
    .await
    .map_err(unavailable)
}
