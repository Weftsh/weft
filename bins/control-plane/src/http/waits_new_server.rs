//! How large a server is that Weft would add, for what a deploy that waits for memory says: by what the autoscaler itself
//! goes by (`Clouds::next_server`), so that the two never differ.

use weft_application::WhereTo;
use weft_domain::TeamId;
use weft_domain::memory_moves::NewServerMemory;

use super::agent::unavailable;
use super::failure::Failure;
use crate::cloud::Cloud;
use crate::state::{AppState, Stores};

/// Who is asked how much memory a server has that Weft would add.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asked {
    /// Those of its size that Weft made, by what they reported: a list never waits for a cloud.
    ItsServers,
    /// Its provider as well, where none of them has.
    TheProviderToo,
}

/// How much memory a server has that Weft would add for `team`, whose apps are as `to` says, if whoever is `asked` says.
pub(super) async fn new_server<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    to: &WhereTo,
    asked: Asked,
) -> Result<Option<NewServerMemory>, Failure> {
    let provider = |kind| -> Option<&Cloud> {
        match asked {
            Asked::ItsServers => None,
            Asked::TheProviderToo => state.provider(kind),
        }
    };
    state.clouds(team).next_server(to, provider).await.map_err(unavailable)
}
