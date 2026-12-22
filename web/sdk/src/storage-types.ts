// What the operations on a team's bucket answer, as `types.ts` types the rest.

/** `StorageView`: the team's bucket, never its secret. An empty `prefix` is the whole bucket. */
export interface StorageView {
  readonly endpoint: string;
  readonly region: string;
  readonly bucket: string;
  readonly prefix: string;
  readonly access_key_id: string;
  readonly connected_at: number;
}

/** `StorageStatus`: the team's bucket, or none (each server keeps its builds on its own disk), and the servers it has
 * stopped answering (decision 0169): the bucket is degraded while any is listed. */
export interface StorageStatus {
  readonly bucket: StorageView | null;
  readonly degraded: readonly BucketUnanswered[];
}

/** `BucketUnanswered`: a server the team's bucket has stopped answering, since when (milliseconds since the epoch, by
 * the control plane's clock) and why, as its last call to the bucket failed. */
export interface BucketUnanswered {
  readonly server: string;
  readonly since: number;
  readonly for_seconds: number;
  readonly why: string;
}

/** `StoragePolicy`: the least-privilege IAM policy for the bucket's key, and the same key on other providers. */
export interface StoragePolicy {
  readonly bucket: string;
  readonly prefix: string;
  readonly iam: string;
  readonly elsewhere: readonly string[];
}
