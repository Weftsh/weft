//! A folder uploaded to deploy (decision 0096): `uploads.create`, the archive sent here when the team has no bucket
//! (`weft_contracts::uploads::SEND_ROUTE`), the agent's fetch of it (`FETCH_ROUTE`), a deploy that names it, and its
//! removal once its build has ended. A team with a bucket sends and fetches it there, by signed URLs, so its bytes
//! never pass through here.

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{post, put};
use http_body_util::BodyExt;
use weft_application::{FetchFrom, SendTo, UploadsError};
use weft_contracts::{CreateUpload, ErrorCode, FolderArchive, UploadReceived, UploadView};
use weft_domain::upload::SEND_WITHIN;
use weft_domain::{Project, ProjectId, RevisionId, TeamId, Upload, UploadId, UploadPlace, UploadRefused};
use weft_ports::UploadStore;

use super::Team;
use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::archives::answered;
use crate::state::{AppState, Stores};

/// `uploads.create` and the archive's own route, merged into the API's under its token and scope checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/uploads", post(create::<S>))
        .route(weft_contracts::uploads::SEND_ROUTE.1, put(receive::<S>))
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
                | UploadRefused::Expired(_)
                | UploadRefused::TooManyHeld => ErrorCode::Conflict,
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

/// The archive of an upload the control plane keeps, checked against its size and SHA-256 as it is taken. The upload
/// is looked up before a byte of the archive is read, no more is read than it was made for, and only once there is
/// room for it, so what a sender makes the control plane hold is what it was told it may.
async fn receive<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path((name, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<UploadReceived>, Failure> {
    let project = state.projects().get(&team, &name).await?;
    let id = upload_id(&id)?;
    let upload = state.uploads().awaited(&team, &project.id, &id).await?;
    let said = headers.get(header::CONTENT_LENGTH).and_then(|length| length.to_str().ok()?.parse().ok());
    if said.is_some_and(|said: u64| said != upload.bytes) {
        return Err(UploadsError::from(UploadRefused::Mismatch(id.to_string())).into());
    }
    let _room = state.archives.room(&team, upload.bytes).await.ok_or_else(no_room)?;
    // Its room is held no longer than the archive could still be taken: one sent a byte at a time is let go.
    let late = |_| UploadsError::from(UploadRefused::Late(id.to_string()));
    let archive = tokio::time::timeout(SEND_WITHIN, whole(&upload, body)).await.map_err(late)??;
    // Up to 100 MB to hash: on a thread of its own, never one that answers requests.
    let (archive, digest) = tokio::task::spawn_blocking(move || {
        let digest = weft_adapter_crypto::sha256_hex(&archive);
        (archive, digest)
    })
    .await
    .map_err(|error| Failure::new(ErrorCode::Internal, format!("hashing the upload stopped: {error}")))?;
    let taken = state.uploads().receive(&team, &id, archive, &digest).await?;
    Ok(Json(UploadReceived { id: taken.id.to_string(), bytes: taken.bytes }))
}

/// All of `upload`'s archive from `body`, refused at the first byte past its size.
async fn whole(upload: &Upload, mut body: Body) -> Result<Vec<u8>, Failure> {
    let most = usize::try_from(upload.bytes).unwrap_or(usize::MAX);
    let mut archive = Vec::new();
    while let Some(piece) = body.frame().await {
        let piece = piece.map_err(|error| {
            Failure::new(ErrorCode::InvalidInput, format!("the folder's archive stopped on its way: {error}"))
        })?;
        let Ok(piece) = piece.into_data() else { continue };
        if archive.len().saturating_add(piece.len()) > most {
            return Err(UploadsError::from(UploadRefused::Mismatch(upload.id.to_string())).into());
        }
        archive.extend_from_slice(&piece);
    }
    Ok(archive)
}

fn no_room() -> Failure {
    Failure::new(
        ErrorCode::Unavailable,
        "the control plane is passing on as many folders as it has room for: send it again in a minute",
    )
}

/// The archive the control plane holds, for a server of the upload's own team, read once there is room for it.
pub(super) async fn fetch<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let id = upload_id(&id)?;
    let upload = state.uploads.get(&agent.team, &id).await.map_err(UploadsError::from)?;
    let upload = upload.filter(|upload| upload.arrived).ok_or_else(|| gone(&id))?;
    let room = state.archives.room(&agent.team, upload.bytes).await.ok_or_else(no_room)?;
    let archive = state.uploads().archive(&agent.team, &id).await?.ok_or_else(|| gone(&id))?;
    Ok(([(header::CONTENT_TYPE, "application/gzip")], answered(archive, room)).into_response())
}

fn gone(id: &UploadId) -> Failure {
    let why = format!(
        "the folder uploaded as {id} is not here: it went once its build ended or after an hour, or it was kept in a \
         bucket the team has let go of; deploy the folder again"
    );
    Failure::new(ErrorCode::NotFound, why)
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
    let (revision, _job) = builds
        .deploy_upload(&*state.uploads, &*state.projects, project, branch, &id, bucket.as_ref())
        .await?;
    Ok(revision)
}

/// What a build is handed in place of a clone, when it was deployed from the `folder` uploaded. The team's bucket is
/// opened, with its secret, only for a folder kept there.
pub(super) async fn archive_for<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    folder: Option<&Upload>,
) -> Result<Option<FolderArchive>, Failure> {
    let Some(upload) = folder else { return Ok(None) };
    let bucket = match upload.place {
        UploadPlace::Bucket => state.storage(team).open(&state.buckets).await?,
        UploadPlace::ControlPlane => None,
    };
    let url = match state.uploads().for_build(upload, bucket.as_ref()) {
        FetchFrom::Bucket(signed) => signed.url,
        FetchFrom::ControlPlane => weft_contracts::uploads::FETCH_ROUTE.1.replace("{id}", upload.id.as_str()),
    };
    Ok(Some(FolderArchive { url, bytes: upload.bytes, sha256: upload.sha256.clone() }))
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
        Err(error) => return tracing::warn!(%revision, %error, "an uploaded folder is left for the sweep"),
    };
    if let Err(error) = state.uploads().ended(project, revision, bucket.as_ref()).await {
        tracing::warn!(%revision, %error, "an uploaded folder is left for the sweep");
    }
}

#[cfg(test)]
#[path = "uploads_intake_tests.rs"]
mod intake_tests;
