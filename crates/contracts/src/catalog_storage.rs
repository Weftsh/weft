//! A team's own bucket's operations (PRD, "Bring your own S3"; decision 0046).

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

pub(crate) const CONNECT: Operation = Operation {
    id: "storage.connect",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/storage",
    cli: &["storage", "connect"],
    mcp_tool: "connect_storage",
    title: "Connect a storage bucket",
    effect: Effect::OVERWRITES.outside(),
    summary: "Connect the team's own S3-compatible bucket: a write, read and delete test runs first, and a refusal \
              names the permission the key lacks",
    inputs: &[
        Input {
            name: "endpoint",
            summary: "The bucket's S3 endpoint, such as https://s3.eu-central-1.amazonaws.com, \
                      https://fra1.digitaloceanspaces.com or https://<account>.r2.cloudflarestorage.com",
            required: true,
            flag: false,
        },
        Input {
            name: "region",
            summary: "The bucket's region, such as eu-central-1, fra1, or auto for R2",
            required: true,
            flag: false,
        },
        Input { name: "bucket", summary: "The bucket's name", required: true, flag: false },
        Input {
            name: "prefix",
            summary: "Where in the bucket Weft keeps its objects: weft unless given; empty for the bucket's root",
            required: false,
            flag: false,
        },
        Input {
            name: "access_key_id",
            summary: "The access key's id, allowed to write, read, delete and list under the prefix",
            required: true,
            flag: false,
        },
        Input {
            name: "secret_access_key",
            summary: "The access key's secret (the CLI reads AWS_SECRET_ACCESS_KEY, or asks)",
            required: true,
            flag: false,
        },
    ],
};

pub(crate) const SHOW: Operation = Operation {
    id: "storage.show",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/storage",
    cli: &["storage", "show"],
    mcp_tool: "show_storage",
    title: "Show the storage bucket",
    effect: Effect::READS,
    summary: "Show the team's connected bucket, never its secret, and any server it has stopped answering; or say \
              that servers keep everything on disk",
    inputs: &[],
};

pub(crate) const DISCONNECT: Operation = Operation {
    id: "storage.disconnect",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/storage",
    cli: &["storage", "disconnect"],
    mcp_tool: "disconnect_storage",
    title: "Disconnect the storage bucket",
    effect: Effect::OVERWRITES,
    summary: "Forget the team's bucket: servers keep new objects on disk, and what is in the bucket stays there",
    inputs: &[],
};

pub(crate) const POLICY: Operation = Operation {
    id: "storage.policy",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/storage/policy",
    cli: &["storage", "policy"],
    mcp_tool: "storage_policy",
    title: "Show the storage key's policy",
    effect: Effect::READS,
    summary: "The least-privilege policy for the key Weft is given: write, read, delete and list under the prefix, \
              and nothing else; as an IAM policy for AWS S3 and MinIO, and in R2's, Spaces' and B2's words",
    inputs: &[
        Input { name: "bucket", summary: "The bucket's name", required: true, flag: false },
        Input {
            name: "prefix",
            summary: "Where in the bucket Weft keeps its objects: weft unless given; empty for the bucket's root",
            required: false,
            flag: false,
        },
    ],
};
