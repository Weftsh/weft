// Who reaches a project, on the wire: who its previews let in, share links, bypass tokens and its firewall
// (decisions 0019, 0020, 0009 and 0056). Kept apart from `types.ts` so each file holds one part of the API.

/** `AccessView`: who a project's previews let in (`team-members`, `org:acme`, `team:acme/design`, `user:octocat`,
 * `share-links`), whether production asks for sign-in too, and whether the project is private. */
export interface Access {
  readonly project: string;
  readonly allowed: readonly string[];
  readonly protect_production: boolean;
  /** No public address: visitors are answered 404, and only the projects in its networks reach it (decision 0167). */
  readonly private: boolean;
}

/** `IpRuleView`: one address or range, written as its network, blocked or let in. */
export interface IpRule {
  readonly range: string;
  readonly action: "block" | "allow";
}

/** `RateLimitView`: at most `requests` from each address in `per_seconds`. */
export interface RateLimit {
  readonly requests: number;
  readonly per_seconds: number;
}

/** `FirewallView`: a project's address rules, in the order they were added, and its rate limit per address
 * (decision 0056). A block wins; once any range is let in, every address no rule lets in is refused. */
export interface Firewall {
  readonly project: string;
  readonly rules: readonly IpRule[];
  readonly rate_limit?: RateLimit;
  /** Cloudflare is in front of the project's custom domains: they answer Cloudflare alone (decision 0102). */
  readonly cloudflare?: boolean;
}

/** `ShareLinkView` */
export interface ShareLinkMade {
  readonly url: string;
  readonly expires_at: number;
}

/** `BypassView`: a token's id and scope (`previews` or `previews-and-production`), never the token. */
export interface BypassToken {
  readonly id: string;
  readonly scope: string;
  readonly created_at: number;
}

/** `BypassCreated`: the token itself, this once. */
export interface BypassMade {
  readonly id: string;
  readonly token: string;
  readonly scope: string;
}
