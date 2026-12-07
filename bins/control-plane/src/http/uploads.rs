//! A folder uploaded to deploy (decision 0096): `uploads.create`, the archive sent here when the team has no bucket
//! (`weft_contracts::uploads::SEND_ROUTE`), the agent's fetch of it (`FETCH_ROUTE`), a deploy that names it, and its
//! removal once its build has ended. A team with a bucket sends and fetches it there, by signed URLs, so its bytes
//! never pass through here.

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Extension, Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{post, put};
use weft_application::{FetchFrom, SendTo, UploadsError};
use weft_contracts::{CreateUpload, ErrorCode, FolderArchive, UploadReceived, UploadView};
use weft_domain::upload::MOST_PACKED;
use weft_domain::{Project, ProjectId, RevisionId, TeamId, UploadId, UploadRefused};
use weft_ports::UploadStore;

use super::Team;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// What a request may carry beside the archive itself.
const SLACK: usize = 64 * 1024;

/// `uploads.create` and the archive's own route, merged into the API's under its token and scope checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    let most = usize::try_from(MOST_PACKED).unwrap_or(usize::MAX).saturating_add(SLACK);
    Router::new()
        .route("/v1/projects/{name}/uploads", post(create::<S>))
        .route(weft_contracts::uploads::SEND_ROUTE.1, put(receive::<S>).layer(DefaultBodyLimit::max(most)))
}

impl From<UploadsError> for Failure {
    fn from(error: UploadsError) -> Self {
        let code = match &error {
            UploadsError::Refused(refused) => match refused {
                UploadRefused::NotFound(_) => ErrorCode::NotFound,
                UploadRefused::NotArrived(_)
                | UploadRefused::Deployed(..)
                | UploadRefused::Arrived(_)
                | UploadRefused::Late(_)
                | UploadRefused::Expired(_) => ErrorCode::Conflict,
                UploadRefused::TooLarge(_)
                | UploadRefused::Digest
                | UploadRefused::Empty
                | UploadRefused::Mismatch(_)
                | UploadRefused::CommitAndUpload => ErrorCode::InvalidInput,
            },
            UploadsError::Build(build) => return build.clone().into(),
            UploadsError::Store(_) | UploadsError::Bucket(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

fn upload_id(id: &str) -> Result<UploadId, Failure> {
    UploadId::parse(id).map_err(|_| UploadsError::from(UploadRefused::NotFound(id.to_owned())).into())
}

async fn create<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<CreateUpload>, JsonRejection>,
) -> Result<(StatusCode, Json<UploadView>), Failure> {
    let Json(input) = body?;
    let project = state.projects().get(&team, &name).await?;
    super::abuse::refuse_taken_down(&state, &project).await?;
    let bucket = state.storage(&team).open(&state.buckets).await?;
    let (upload, to) = state.uploads().create(&project, input.bytes, &input.sha256, bucket.as_ref()).await?;
    let (url, expires_at) = match to {
        SendTo::Bucket(signed) => (signed.url, signed.expires_at),
        SendTo::ControlPlane { until } => {
            (format!("/v1/projects/{}/uploads/{}", project.name, upload.id), until)
        }
    };
    let view = UploadView {
        id: upload.id.to_string(),
        project: project.name.to_string(),
        place: upload.place.name().to_owned(),
        method: "PUT".to_owned(),
        url,
        bytes: upload.bytes,
        expires_at: expires_at.as_millis(),
    };
    Ok((StatusCode::CREATED, Json(view)))
}

/// The archive of an upload the control plane keeps, checked against its size and SHA-256 as it is taken.
async fn receive<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, id)): Path<(String, String)>,
    archive: Bytes,
) -> Result<Json<UploadReceived>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let id = upload_id(&id)?;
    let found = state.uploads.get(&team, &id).await.map_err(UploadsError::from)?;
    if found.is_none_or(|upload| upload.project != project.id) {
        return Err(UploadsError::from(UploadRefused::NotFound(id.to_string())).into());
    }
    // Up to 100 MB to hash: on a thread of its own, never one that answers requests.
    let (archive, digest) = tokio::task::spawn_blocking(move || {
        let digest = weft_adapter_crypto::sha256_hex(&archive);
        (archive.to_vec(), digest)
    })
    .await
    .map_err(|error| Failure::new(ErrorCode::Internal, format!("hashing the upload stopped: {error}")))?;
    let taken = state.uploads().receive(&team, &id, archive, &digest).await?;
    Ok(Json(UploadReceived { id: taken.id.to_string(), bytes: taken.bytes }))
}

/// The archive the control plane holds, for a server of the upload's own team.
pub(super) async fn fetch<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let id = upload_id(&id)?;
    let Some(archive) = state.uploads().archive(&agent.team, &id).await? else {
        let gone = format!(
            "the folder uploaded as {id} is not here: it went once its build ended or after an hour, or it was kept \
             in a bucket the team has let go of; deploy the folder again"
        );
        return Err(Failure::new(ErrorCode::NotFound, gone));
    };
    Ok(([(header::CONTENT_TYPE, "application/gzip")], archive).into_response())
}

/// A deploy of `branch` from the folder uploaded as `upload`.
pub(super) async fn deploy<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    branch: &str,
    upload: &str,
) -> Result<weft_domain::Revision, Failure> {
    let id = upload_id(upload)?;
    let bucket = state.storage(&project.team).open(&state.buckets).await?;
    let builds = state.builds();
    let (revision, _job) =
        builds.deploy_upload(&*state.uploads, project, branch, &id, bucket.as_ref()).await?;
    Ok(revision)
}

/// What the build of `revision` is handed in place of a clone, when it was deployed from a folder.
pub(super) async fn archive_for<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    project: &ProjectId,
    revision: &RevisionId,
) -> Result<Option<FolderArchive>, Failure> {
    let bucket = state.storage(team).open(&state.buckets).await?;
    let Some((upload, from)) = state.uploads().for_build(project, revision, bucket.as_ref()).await? else {
        return Ok(None);
    };
    let url = match from {
        FetchFrom::Bucket(signed) => signed.url,
        FetchFrom::ControlPlane => weft_contracts::uploads::FETCH_ROUTE.1.replace("{id}", upload.id.as_str()),
    };
    Ok(Some(FolderArchive { url, bytes: upload.bytes, sha256: upload.sha256 }))
}

/// Removes the folder `revision` was deployed from, now that its build has ended; one the bucket would not let go
/// of is left for the sweep, and said in the control plane's own log.
pub(super) async fn ended<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    project: &ProjectId,
    revision: &RevisionId,
) {
    let bucket = match state.storage(team).open(&state.buckets).await {
        Ok(bucket) => bucket,
        Err(error) => return eprintln!("uploads: {revision}'s folder is left for the sweep: {error}"),
    };
    if let Err(error) = state.uploads().ended(project, revision, bucket.as_ref()).await {
        eprintln!("uploads: {revision}'s folder is left for the sweep: {error}");
    }
}
