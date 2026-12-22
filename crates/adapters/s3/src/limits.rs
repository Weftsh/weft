//! What bounds a call to a bucket: how much of its answer is read. The bucket is whatever a team named (decision 0046),
//! and any server that holds its key writes there, so that is not left to it.

/// S3's own most for an object sent in one request, as Weft sends each of its own: nothing larger is one of them.
pub(crate) const LARGEST_FILE: u64 = 5 * 1024 * 1024 * 1024;
