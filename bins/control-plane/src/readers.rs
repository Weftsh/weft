//! Holds an MCP client a person let in to read alone (decision 0241) to what that is: the reads the contract names
//! (`weft_contracts::read_only`), of every project of the team or of those the person chose. It is asked in front of every
//! route, and lets through only what it knows: a route outside the contract, or an operation nobody has named, is refused.

use weft_contracts::{ErrorCode, Guard, Operation, read_only};
use weft_domain::{Readable, TeamId};

use crate::http::Failure;
use crate::state::{AppState, Stores};

/// What a request asks for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asks<'a> {
    pub(crate) operation: Option<&'static Operation>,
    pub(crate) team: Option<&'a TeamId>,
    /// The project its path names.
    pub(crate) project: Option<&'a str>,
}

pub(crate) async fn hold<S: Stores>(
    state: &AppState<S>,
    reads: &Readable,
    asks: Asks<'_>,
) -> Result<(), Failure> {
    let Some(operation) = asks.operation.filter(|op| read_only::reads(op)) else {
        return Err(Failure::new(ErrorCode::Forbidden, read_only::ONLY_READS));
    };
    // Who it is, and the list of projects, which its handler keeps to those it may read.
    if operation.guard == Guard::Anyone || !operation.in_path("name") {
        return Ok(());
    }
    if *reads == Readable::Every {
        return Ok(());
    }
    // By the project's id: one made with the name of a project since deleted is another.
    let (Some(team), Some(name)) = (asks.team, asks.project) else {
        return Err(Failure::new(ErrorCode::Forbidden, read_only::NOT_CHOSEN));
    };
    match state.projects().get(team, name).await {
        Ok(project) if reads.reaches(&project.id) => Ok(()),
        Ok(_) | Err(weft_application::ProjectError::NotFound(_)) => {
            Err(Failure::new(ErrorCode::Forbidden, read_only::NOT_CHOSEN))
        }
        Err(error) => Err(error.into()),
    }
}
