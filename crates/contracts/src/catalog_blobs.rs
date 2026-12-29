//! Blobs' operations (decision 0058), listed in `OPERATIONS`.

use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const PROJECT: Input = Input { name: "name", summary: "The project's name", required: true, flag: false };

const PATH: Input = Input {
    name: "path",
    summary: "Where the file is within the project: letters, digits, `.`, `_`, `-` and `=`, in parts separated by `/`, \
              such as avatars/ada.png",
    required: true,
    flag: false,
};

pub(crate) const UPLOAD: Operation = Operation {
    id: "blobs.upload",
    guard: Guard::Blobs,
    method: Method::Post,
    path: "/v1/projects/{name}/blobs",
    cli: &["blobs", "put"],
    mcp_tool: "upload_blob",
    title: "Get a link to upload a file",
    effect: Effect::OVERWRITES.outside(),
    summary: "A URL to PUT a file to, in the team's own bucket, for 15 minutes: the file goes straight there, never \
              through Weft, and replaces any file at that path",
    inputs: &[PROJECT, PATH],
};

pub(crate) const URL: Operation = Operation {
    id: "blobs.url",
    guard: Guard::Blobs,
    method: Method::Get,
    path: "/v1/projects/{name}/blobs/url",
    cli: &["blobs", "url"],
    mcp_tool: "blob_url",
    title: "Get a link to a file",
    effect: Effect::LINKS.outside(),
    summary: "A URL anyone holding it can GET a file from, straight from the team's own bucket, until it expires",
    inputs: &[
        PROJECT,
        PATH,
        Input {
            name: "expires",
            summary: "Seconds the URL lasts, 1 to 604800 (7 days) [default: 3600]",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const LIST: Operation = Operation {
    id: "blobs.list",
    guard: Guard::Blobs,
    method: Method::Get,
    path: "/v1/projects/{name}/blobs",
    cli: &["blobs", "list"],
    mcp_tool: "list_blobs",
    title: "List a project's files",
    effect: Effect::READS.outside().strangers(),
    summary: "A project's files, by path, with their sizes and when each was written: the first thousand",
    inputs: &[
        PROJECT,
        Input {
            name: "prefix",
            summary: "List only the paths that start with this, such as avatars/ [default: every path]",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const DELETE: Operation = Operation {
    id: "blobs.delete",
    guard: Guard::Blobs,
    method: Method::Delete,
    path: "/v1/projects/{name}/blobs",
    cli: &["blobs", "rm"],
    mcp_tool: "delete_blob",
    title: "Delete a file",
    effect: Effect::OVERWRITES.outside(),
    summary: "Remove a file from the project's blobs; removing one that is not there is done too",
    inputs: &[PROJECT, PATH],
};
