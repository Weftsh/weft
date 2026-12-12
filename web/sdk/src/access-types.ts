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

/** `ShareLinkView`: the link itself, shown once to whoever made it, and the id it is listed and revoked by. */
export interface ShareLinkMade {
  readonly url: string;
  readonly expires_at: number;
  readonly id: string;
}

/** `ShareLinkRecordView`: one link the team made, as `share_links.list` shows it, never the link itself (decision
 * 0186). Who made and revoked it are named as the activity log names them. */
export interface ShareLinkRecord {
  readonly id: string;
  /** The branch whose preview it opens. */
  readonly branch: string;
  readonly made_by: string;
  readonly made_at: number;
  readonly expires_at: number;
  readonly revoked_by?: string;
  readonly revoked_at?: number;
}

/** `ShareLinkRevoked`: the revocation that stands, and whether this request was it (`false` when it already was). */
export interface ShareLinkRevoked {
  readonly link: ShareLinkRecord;
  readonly revoked_now: boolean;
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

/** What the operations on who reaches a project answer, by operation id: part of `Outputs` (`types.ts`). */
export interface AccessAnswers {
  "access.show": Access;
  "access.allow": Access;
  "access.deny": Access;
  "access.protect_production": Access;
  "access.private": Access;
  "firewall.show": Firewall;
  "firewall.block": Firewall;
  "firewall.allow": Firewall;
  "firewall.remove": Firewall;
  "firewall.limit": Firewall;
  "share.create": ShareLinkMade;
  "share_links.list": { readonly links: readonly ShareLinkRecord[] };
  "share_links.revoke": ShareLinkRevoked;
  "bypass.list": { readonly tokens: readonly BypassToken[] };
  "bypass.create": BypassMade;
  "bypass.revoke": { readonly id: string; readonly revoked: boolean };
}
