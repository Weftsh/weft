// A project's custom domains as the API answers them (decisions 0064, 0098 and 0102): the records to make at their
// DNS provider and where each stands as a visitor finds it.

/** `DomainRecord`: one record to make at the DNS provider of a custom domain's zone (decision 0064). */
export interface DomainRecord {
  readonly type: "CNAME" | "A" | "AAAA";
  /** Its name in its zone: `www`, or `@` for the zone itself. */
  readonly name: string;
  readonly zone: string;
  readonly value: string;
}

/** `DomainView` */
export interface Domain {
  readonly domain: string;
  readonly url: string;
  /** Left out while the domain needs an address and production runs on no server yet. */
  readonly records?: readonly DomainRecord[];
  /** Where it stands as a visitor finds it (decision 0098); left out where the control plane does not check. */
  readonly status?: DomainStatus;
  /** For `elsewhere`, what it points at; for `certificate` and `unchecked`, why; for `cloudflare`, why production
   * serves no certificate for it yet, left out once it does. */
  readonly status_detail?: string;
}

/** Where a custom domain stands: no record yet, pointing somewhere else, pointing at production with no certificate
 * served for it yet, live, live over HTTP (a name no public authority issues for), DNS gave no answer, or resolving
 * to Cloudflare, which Weft cannot see past (decision 0102). */
export type DomainStatus = "waiting" | "elsewhere" | "certificate" | "live" | "http" | "unchecked" | "cloudflare";

/** `DomainTarget`: where a project's production is reached, as a custom domain's DNS points at it (decision 0064). */
export interface DomainTarget {
  /** Production's own name on the platform domain, `<project>-<scope>.<platform domain>`, such as
   * `shop-r7yy2576.apps.example.com`. */
  readonly host: string;
  /** Whether Weft publishes `host` in DNS, so a subdomain may be a CNAME to it. Otherwise, and at a zone's
   * apex, a domain points at `addresses`. */
  readonly published: boolean;
  /** The addresses production is reached at; none while it runs on no server and the team has no edge. */
  readonly addresses: readonly string[];
}
