// Deep docs for each /marketplace/<slug> page. Catalog identity stays in marketplace-catalog.json;
// per-app fit / ops / how-to copy lives in content-marketplace-apps.ts.

import type { Page } from "./content";
import { isAvailable, type MarketplaceApp } from "./data/marketplace";
import { MARKETPLACE_DETAILS } from "./content-marketplace-apps";
import { neonAvailable } from "./content-marketplace-neon";

export interface MarketplaceDetail {
  /** SEO description (70–160 chars); titles come from marketplaceAppPage(). */
  description: string;
  /** Hero pitch under the catalog summary. */
  pitch: string;
  /** Why this fits a boring-VPS Weft stack. */
  fit: string;
  /** Honest comparison vs managed alternatives. */
  vsManaged: string;
  technical: {
    runs: string;
    footprint: string;
    storage: string;
    ports: string;
    env: string;
  };
  steps: { title: string; body: string }[];
}

/** What an app's drawing says of it: what joins it to yours, the port where one is settled, and what it works for
 *  when that is not an app of yours. Neon has a drawing of its own. */
interface MarketplaceJoin {
  by: string;
  port?: number;
  outside?: string;
}

const MARKETPLACE_JOINS: Record<string, MarketplaceJoin> = {
  logto: { by: "sign-in" },
  authentik: { by: "single sign-on" },
  valkey: { by: "REDIS_URL", port: 6379 },
  garage: { by: "the S3 API" },
  seaweedfs: { by: "files and objects" },
  lago: { by: "usage events" },
  svix: { by: "webhooks to send" },
  umami: { by: "pageviews" },
  "plausible-ce": { by: "pageviews" },
  glitchtip: { by: "SENTRY_DSN" },
  "uptime-kuma": { by: "uptime checks" },
  meilisearch: { by: "MEILI_HOST", port: 7700 },
  typesense: { by: "TYPESENSE_API_KEY", port: 8108 },
  n8n: { by: "workflows" },
  inngest: { by: "INNGEST_EVENT_KEY" },
  "trigger-dev": { by: "TRIGGER_API_URL" },
  soketi: { by: "live messages" },
  listmonk: { by: "mail to send" },
  gotenberg: { by: "GOTENBERG_URL", port: 3000 },
  "actions-runner": { by: "jobs", outside: "GitHub" },
};

export function joinFor(id: string): MarketplaceJoin {
  const join = MARKETPLACE_JOINS[id];
  if (!join) {
    throw new Error(`missing marketplace drawing for catalog id ${id}`);
  }
  return join;
}

/** The page of an app that can be installed, given the memory it needs. An app without one here stops the site's build
 *  the day it is available, so that no page of one speaks of a plan. */
const MARKETPLACE_AVAILABLE: Record<string, (memory: string) => MarketplaceDetail> = {
  neon: neonAvailable,
};

export function memoryOf({ id, memory_mb: mb }: MarketplaceApp): string {
  if (!mb) throw new Error(`the catalog has no memory for ${id}, which can be installed`);
  return mb % 1024 === 0 ? `${mb / 1024} GB` : `${mb} MB`;
}

export function detailFor(app: MarketplaceApp): MarketplaceDetail {
  if (isAvailable(app)) {
    const written = MARKETPLACE_AVAILABLE[app.id];
    if (!written) throw new Error(`${app.id} can be installed, and its page has no text that says so`);
    return written(memoryOf(app));
  }
  const detail = MARKETPLACE_DETAILS[app.id];
  if (!detail) {
    throw new Error(`missing marketplace detail copy for catalog id ${app.id}`);
  }
  return detail;
}

/** Page meta for a catalog app; kept out of PAGES so site-wide sweeps stay fast. */
export function marketplaceAppPage(app: MarketplaceApp): Page {
  const detail = detailFor(app);
  const title = `${app.name} · Weft Marketplace`.slice(0, 65);
  return {
    path: `/marketplace/${app.id}`,
    title,
    description: detail.description,
  };
}

export function marketplaceAppPages(apps: readonly MarketplaceApp[]): Page[] {
  return apps.map(marketplaceAppPage);
}
