//! `weft deploy`: a branch or a commit from the repository, or (decision 0096) a folder on this machine, packed here,
//! sent where the team keeps its data and deployed, or an archive already sent with `weft uploads create`, which this
//! module answers too. A folder's archive goes straight to the team's bucket by the URL the control plane signed,
//! never with the Weft token; without a bucket, to the control plane with it.

use std::path::Path;

use weft_contracts::{
    ApiError, CreateUpload, DeployPlan, DeploymentView, ErrorCode, StartDeploy, UploadReceived, UploadView,
};

use weft_ports::{MOST_REFUSAL, text_at_most};

use crate::Done;
use crate::args::{DeployArgs, UploadsCommand};
use crate::blobs::{bucket, refused, unreachable};
use crate::client::{Client, segment};
use crate::folder;
use crate::tables::bytes;

/// A folder as it was packed: where it was, how many files, how large the archive.
#[derive(Debug)]
pub(crate) struct PackedFolder {
    pub folder: String,
    pub files: usize,
    pub bytes: u64,
}

/// What a deploy from a folder, or `weft uploads create`, did.
#[derive(Debug)]
pub(crate) enum FolderDone {
    /// Where to send an archive by hand.
    Upload(UploadView),
    /// The folder packed and sent to `place` (`bucket` or `control-plane`), and the deploy it became.
    Deploying { packed: PackedFolder, place: String, project: String, deployment: Box<DeploymentView> },
    /// The folder packed, nothing sent, and what the deploy would do.
    Plan { packed: PackedFolder, project: String, plan: Box<DeployPlan> },
}

/// `weft deploy`, of `project` and from `here` (the folder the command runs in).
pub(crate) fn execute(
    client: &Client,
    args: DeployArgs,
    project: String,
    here: &Path,
) -> Result<Done, ApiError> {
    let path = format!("/v1/projects/{}/deployments", segment(&project));
    let Some(folder) = args.folder else {
        let deploy = StartDeploy {
            branch: args.branch,
            commit: args.commit,
            dry_run: args.dry_run,
            upload: args.upload,
        };
        return if args.dry_run {
            client.post(&path, &deploy).map(|plan| Done::DeployPlan(project, plan))
        } else {
            client.post(&path, &deploy).map(|d| Done::Deploying(project, d))
        };
    };
    let at = here.join(&folder);
    let packed = folder::pack(&at)?;
    let size = u64::try_from(packed.archive.len()).unwrap_or(u64::MAX);
    // Its whole path, so `--folder .` says which folder it was.
    let shown = std::fs::canonicalize(&at).unwrap_or(at);
    let summary = PackedFolder { folder: shown.display().to_string(), files: packed.files, bytes: size };
    if args.dry_run {
        let deploy = StartDeploy { branch: args.branch, dry_run: true, ..StartDeploy::default() };
        let plan = client.post(&path, &deploy)?;
        return Ok(Done::Folder(FolderDone::Plan { packed: summary, project, plan }));
    }
    let create = CreateUpload { bytes: size, sha256: weft_adapter_crypto::sha256_hex(&packed.archive) };
    // Never under the command's idempotency key, which is the deploy's: an upload nobody deploys goes within the hour.
    let upload: UploadView =
        client.post_without_key(&format!("/v1/projects/{}/uploads", segment(&project)), &create)?;
    send(client, &upload, &packed.archive)?;
    let deploy = StartDeploy { branch: args.branch, upload: Some(upload.id), ..StartDeploy::default() };
    let deployment = client.post(&path, &deploy)?;
    Ok(Done::Folder(FolderDone::Deploying { packed: summary, place: upload.place, project, deployment }))
}

/// `weft uploads create`, of `project`.
pub(crate) fn uploads(client: &Client, command: UploadsCommand, project: &str) -> Result<Done, ApiError> {
    let UploadsCommand::Create { bytes, sha256, .. } = command;
    let path = format!("/v1/projects/{}/uploads", segment(project));
    client.post(&path, &CreateUpload { bytes, sha256 }).map(|view| Done::Folder(FolderDone::Upload(view)))
}

/// Sends `archive` where `upload` says: the team's bucket by its signed URL alone, or the control plane.
fn send(client: &Client, upload: &UploadView, archive: &[u8]) -> Result<(), ApiError> {
    if upload.url.starts_with('/') {
        let _taken: UploadReceived = client.put_archive(&upload.url, archive)?;
        return Ok(());
    }
    let mut answer = bucket(client.trust(), archive.len() as u64)
        .put(&upload.url)
        .header("Content-Type", "application/gzip")
        .send(archive)
        .map_err(|error| unreachable(&upload.url, &error))?;
    let status = answer.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(());
    }
    let body = text_at_most(answer.body_mut().as_reader(), MOST_REFUSAL).unwrap_or_default();
    let why = format!("the bucket refused the folder's archive ({})", refused(status, &body));
    Err(ApiError::new(ErrorCode::Unavailable, why))
}

/// "Deploying shop (main) as dep_…: building." and its URL.
pub(crate) fn deploying(project: &str, d: &DeploymentView) -> String {
    format!(
        "Deploying {project} ({}) as {}: building.\nIt serves at its URL once a server has built it.\n  url   {}",
        d.branch, d.id, d.url
    )
}

fn packed(folder: &PackedFolder) -> String {
    let files = if folder.files == 1 { "1 file".to_owned() } else { format!("{} files", folder.files) };
    format!("Packed {files} ({}) from {}.", bytes(folder.bytes), folder.folder)
}

pub(crate) fn text(done: &FolderDone, now: u64) -> String {
    match done {
        FolderDone::Upload(upload) => {
            let within = crate::uptime::span(upload.expires_at.saturating_sub(now));
            let to = if upload.place == "bucket" {
                "to the team's bucket at this URL, as it is"
            } else {
                "to the control plane at this path, with the same token"
            };
            format!(
                "Send the archive ({}) by PUT {to}, within {within}; then deploy it with `weft deploy {} --upload {}`:\n  {}",
                bytes(upload.bytes),
                upload.project,
                upload.id,
                upload.url
            )
        }
        FolderDone::Deploying { packed: folder, place, project, deployment } => {
            let to = if place == "bucket" { "the team's bucket" } else { "the control plane" };
            format!("{}\nUploaded to {to}.\n{}", packed(folder), deploying(project, deployment))
        }
        FolderDone::Plan { packed: folder, project, plan } => {
            format!("{} Nothing was sent.\n{}", packed(folder), crate::changes::deploy_plan(project, plan))
        }
    }
}

pub(crate) fn json(done: &FolderDone) -> serde_json::Result<String> {
    match done {
        FolderDone::Upload(upload) => serde_json::to_string_pretty(upload),
        FolderDone::Deploying { deployment, .. } => serde_json::to_string_pretty(deployment),
        FolderDone::Plan { plan, .. } => serde_json::to_string_pretty(plan),
    }
}
