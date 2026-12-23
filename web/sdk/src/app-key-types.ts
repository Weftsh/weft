// A project's production key on the wire (decision 0187): how it stands, never the key itself, which only
// production's app is given, and what a rotation did. Kept apart from `types.ts` so each file holds one part of the API.

import type { Redeploy } from "./env-types.ts";

/** `AppKeyView`: how a project's production key (`WEFT_TOKEN`) stands. */
export interface AppKey {
  readonly project: string;
  /** How many times it was rotated: 0 until its first rotation. */
  readonly rotations: number;
  /** Who rotated it last, as the activity log names them, and when. */
  readonly rotated_by?: string;
  readonly rotated_at?: number;
  /** Whether the deployment production serves was given the key now in use; absent while it serves none. */
  readonly production_holds_it?: boolean;
  /** The deployment production serves, when that was made as a preview and promoted before a promote built it again as
   * production's: it holds the previews' key, whatever was rotated, until it is promoted again. */
  readonly production_serves_preview?: string;
}

/** `AppKeyRotated`: the key as it stands from a rotation, and what was deployed again so production's app is given the
 * new one. */
export interface AppKeyRotated {
  readonly key: AppKey;
  readonly redeploys: readonly Redeploy[];
  /** Why production was not deployed again, when it was not: until it is, its app's key is refused. */
  readonly kept?: readonly string[];
}

/** What the API answers for a project's production key. */
export interface AppKeyAnswers {
  "app_key.get": AppKey;
  "app_key.rotate": AppKeyRotated;
}
