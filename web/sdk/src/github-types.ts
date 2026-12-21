/** One repository Weft's GitHub App reads for the team. */
export interface GitHubRepository {
  readonly repo: string;
  readonly private: boolean;
  /** GitHub's default branch, when the App listing named one. */
  readonly default_branch?: string;
}

/** `GitHubRepositories`: what Weft's GitHub App reads for the team, and where to install it on more. */
export interface GitHubRepositories {
  readonly install_url: string;
  readonly repositories: readonly GitHubRepository[];
}
