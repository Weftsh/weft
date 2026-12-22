// Which catalog apps have a page of their own at /marketplace/<id>, and what it says. An app you can install has one,
// written from the catalog's own fields, so it is there the day its status changes. One that is still coming has one
// only where something is decided of it alone (content-marketplace-apps.ts): never the same page with the name changed.

import type { Page } from "./content.ts";
import { PLANNED, type PlannedApp } from "./content-marketplace-apps.ts";
import type { MarketplaceApp } from "./data/marketplace.ts";

export interface MarketplaceAppPage extends Page {
  app: MarketplaceApp;
  available: boolean;
  lead: string;
  rows: PlannedApp["plan"];
  today?: PlannedApp["today"];
  final: string;
}

function fromCatalog(app: MarketplaceApp): Omit<MarketplaceAppPage, "path" | "app" | "available"> {
  const { byo_s3, scheduled, restore } = app.backup;
  const said = (needed: boolean, fallback?: string) => {
    if (needed) return " You choose it.";
    return fallback ? ` ${fallback} unless you choose another.` : "";
  };
  return {
    title: `${app.name} on your own servers · Weft`,
    description: `${app.name}: ${app.summary}. From Weft's marketplace, run on servers you own.`,
    lead: `${app.summary}. It runs on one of your servers, beside the projects you deploy.`,
    rows: [
      ...app.exports.map(({ name, summary }) => ({ what: name, how: `${summary}.` })),
      ...app.config.map((c) => ({ what: c.key, how: `${c.summary}.${said(c.required, c.default)}` })),
      ...(byo_s3
        ? [
            {
              what: "Backups",
              how: `To an S3 bucket of your own, when you ask${scheduled ? " or on a schedule" : ""}${restore ? ", and restored from the one you pick" : ""}.`,
            },
          ]
        : []),
    ],
    final: `Run ${app.name} beside your app`,
  };
}

/** An app's page, or nothing where there is nothing true and particular to say of it yet. */
export function marketplaceAppPage(app: MarketplaceApp): MarketplaceAppPage | undefined {
  const page = { app, path: `/marketplace/${app.id}`, available: app.status === "available" };
  if (page.available) return { ...page, ...fromCatalog(app) };
  const planned = PLANNED[app.id];
  if (!planned) return undefined;
  const { plan, ...said } = planned;
  return { ...page, ...said, rows: plan };
}

export function marketplaceAppPages(apps: readonly MarketplaceApp[]): MarketplaceAppPage[] {
  return apps.flatMap((app) => marketplaceAppPage(app) ?? []);
}
