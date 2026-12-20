// A team's private networks, on the wire (decision 0167): the projects in one reach each other at
// `http://<project>.internal`, and no other app reaches them that way. Kept apart from `types.ts` so each file holds
// one part of the API.

/** `NetworkView`: a network and the projects it holds. */
export interface Network {
  readonly name: string;
  /** The projects it holds, by name, in order; each reaches every other at `http://<project>.internal`. */
  readonly projects: readonly string[];
  /** Whether a preview with no partner of its own branch reaches the other project's production. */
  readonly previews_reach_production: boolean;
}

/** `NetworkDeleted`: what deleting a network did. */
export interface NetworkDeleted {
  readonly network: string;
  /** Whether the team had it. */
  readonly deleted: boolean;
}

/** `ProjectDeleted`: what deleting a project did (decision 0193). */
export interface ProjectDeleted {
  /** The project's name, free again for a new project. */
  readonly name: string;
  /** The custom domains that pointed at it, which now point at nothing. */
  readonly domains: readonly string[];
}
