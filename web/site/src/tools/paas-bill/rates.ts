// What Railway, Render, Heroku and DigitalOcean say they charge, each number with the page it was read from. A price
// with no page of its vendor's own to point at has no place here, and neither has one nobody has read again for long:
// the page shows `READ`. DigitalOcean's were read on the pages themselves, the other three's through a web search held to
// each vendor's site. Weft's own price and the droplet's are in `../vercel-savings/rates.ts`, with the rest of the site's.

/** Dollars, for a month where nothing else is said, and the vendor's page that says so. */
export interface Price {
  usd: number;
  from: string;
}

/** The day every price below was last read. */
export const READ = "22 December 2026";

const RAILWAY_PLANS = "https://railway.com/pricing";
const RENDER_PRICES = "https://render.com/pricing";
const HEROKU_PRICES = "https://www.heroku.com/pricing/";
const HEROKU_BILLING = "https://devcenter.heroku.com/articles/usage-and-billing";
const DIGITALOCEAN = "https://docs.digitalocean.com/products/databases";

export const RAILWAY = {
  /** One person's plan. It has $5 of use in it, and volumes of 5 GB at most. */
  hobby: { usd: 5, from: RAILWAY_PLANS },
  /** A workspace's, however many people are in it. It has $20 of use in it. */
  pro: { usd: 20, from: RAILWAY_PLANS },
  /** Use, counted as it happens: a GB of memory and a whole CPU held for a month, a GB kept, a GB sent out. */
  memoryGb: { usd: 10, from: RAILWAY_PLANS },
  cpu: { usd: 20, from: RAILWAY_PLANS },
  volumeGb: { usd: 0.15, from: RAILWAY_PLANS },
  trafficGb: { usd: 0.05, from: RAILWAY_PLANS },
} as const satisfies Record<string, Price>;

export const RENDER = {
  /** One person's workspace, with 5 GB of traffic, and a team's, however many are in it, with 25 GB. */
  hobby: { usd: 0, from: RENDER_PRICES },
  pro: { usd: 25, from: RENDER_PRICES },
  /** A web service or a background worker with half a CPU and 512 MB. */
  app: { usd: 7, from: RENDER_PRICES },
  /** The smallest Postgres that does not expire, with 256 MB; what it keeps is by the GB. */
  postgres: { usd: 6, from: RENDER_PRICES },
  postgresGb: { usd: 0.3, from: RENDER_PRICES },
  /** Key Value with 256 MB. */
  redis: { usd: 10, from: "https://render.com/articles/saas-hosting-cost" },
  trafficGb: { usd: 0.15, from: "https://render.com/docs/outbound-bandwidth" },
} as const satisfies Record<string, Price>;
export const RENDER_TRAFFIC_GB = { hobby: 5, pro: 25 } as const;

export const HEROKU = {
  /** A Basic dyno: 512 MB, always on, one for each kind of process an app has. */
  app: { usd: 7, from: HEROKU_BILLING },
  /** Postgres Essential-1, with 10 GB: Essential-0 has 1 GB. */
  postgres: { usd: 9, from: "https://www.heroku.com/blog/heroku-postgres-essential-launch/" },
  /** Key-Value Store Premium-0, with 50 MB: Mini's 25 MB are lost when it restarts. */
  redis: { usd: 15, from: HEROKU_PRICES },
} as const satisfies Record<string, Price>;
/** Not billed, up to 2 TB for each app: https://devcenter.heroku.com/articles/limits */
export const HEROKU_TRAFFIC_GB = 2_000;

/** What a team on Weft pays for the two things Weft does not run, from the vendor of the server beside it. */
export const DIGITALOCEAN_DATA = {
  /** Managed PostgreSQL, the smallest single node, with 1 GB of memory. */
  postgres: { usd: 15, from: `${DIGITALOCEAN}/postgresql/details/pricing/` },
  /** Managed Valkey, which speaks Redis, with 1 GB of memory. */
  redis: { usd: 15, from: `${DIGITALOCEAN}/valkey/details/pricing/` },
} as const satisfies Record<string, Price>;
/** What each month of the droplet has in it: https://www.digitalocean.com/pricing/droplets */
export const DROPLET_TRAFFIC_GB = 4_000;

/** The pages to read before believing any of it. */
export const PRICE_PAGES = [
  { name: "Railway", href: RAILWAY_PLANS },
  { name: "Render", href: RENDER_PRICES },
  { name: "Heroku", href: HEROKU_PRICES },
  { name: "DigitalOcean", href: "https://www.digitalocean.com/pricing" },
] as const;
