//! `weft members`: who belongs to the team.

use weft_contracts::{AddMember, ApiError};

use crate::args::MembersCommand;
use crate::client::{Client, segment};
use crate::done::Done;

pub(crate) fn execute(client: &Client, command: MembersCommand) -> Result<Done, ApiError> {
    match command {
        MembersCommand::Add { login } => {
            client.post("/v1/members", &AddMember { login }).map(Done::MemberAdded)
        }
        MembersCommand::List => client.get("/v1/members").map(Done::Members),
        MembersCommand::Remove { login } => {
            client.delete(&format!("/v1/members/{}", segment(&login))).map(Done::MemberRemoved)
        }
    }
}
