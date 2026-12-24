//! Which of the control plane's secret keys each server and each deployment's app was last given (decision 0176).

use std::future::Future;

use weft_domain::{ProjectId, RevisionId, ServerId, TeamId};

use crate::{DeploymentStoreError, KeyId, ServerStoreError};

/// A server, with its team, that is not yet on the key a rotation keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerOnKey {
    pub server: ServerId,
    pub team: TeamId,
}

/// A deployment in service, by its project and revision, whose app is not yet on the key a rotation keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InService {
    pub project: ProjectId,
    pub revision: RevisionId,
}

/// The key each server last called in with.
///
/// - `key_server` records the key `server`'s agent called in with, in place of the one before, and says whether the
///   server has a record to keep it in: one whose agent never called in has none, and is left without.
/// - `servers_off` lists the servers that are not retired and whose recorded key is not `key`, or that have none,
///   sorted by id: the servers a rotation has still to reach, offline ones too.
pub trait KeyedServers: Send + Sync {
    fn key_server(
        &self,
        server: &ServerId,
        key: &KeyId,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn servers_off(
        &self,
        key: &KeyId,
    ) -> impl Future<Output = Result<Vec<ServerOnKey>, ServerStoreError>> + Send;
}

/// The key each revision's app was given when it was built.
///
/// - `key_revision` records the key a project's revision was given, in place of the one before; an unknown revision
///   is `UnknownRevision`. `revision_key` reads it: `None` for a revision built before keys were recorded.
/// - `in_service_off` lists the revisions in service, which are those `DeploymentStore::routed` names: the one each
///   production serves, and each branch's newest ready one that is neither removed nor production's build of a promoted
///   preview. Of them it lists those whose recorded key is not `key`, or that have none, by project and then revision.
pub trait KeyedRevisions: Send + Sync {
    fn key_revision(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        key: &KeyId,
    ) -> impl Future<Output = Result<(), DeploymentStoreError>> + Send;

    fn revision_key(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> impl Future<Output = Result<Option<KeyId>, DeploymentStoreError>> + Send;

    fn in_service_off(
        &self,
        key: &KeyId,
    ) -> impl Future<Output = Result<Vec<InService>, DeploymentStoreError>> + Send;
}
