import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { describe, it } from "node:test";

import { marketplaceAppPages } from "./content-marketplace-details.ts";
import type { MarketplaceCatalog } from "./data/marketplace.ts";

const catalog = readFileSync(new URL("./data/marketplace-catalog.json", import.meta.url), "utf8");
const { apps } = JSON.parse(catalog) as MarketplaceCatalog;
const as = (status: string) => apps.map((app) => ({ ...app, status }));

describe("marketplaceAppPages", () => {
  it("gives an app that is still coming a page only where something is decided of it alone", () => {
    const pages = marketplaceAppPages(as("coming_soon"));
    assert.deepEqual(
      pages.map((page) => page.path),
      ["/marketplace/neon"],
    );
    for (const page of pages) assert.match(page.lead, /it cannot be installed yet/);
  });

  it("gives every app a page of its own the day it can be installed, and no longer calls it planned", () => {
    const pages = marketplaceAppPages(as("available"));
    assert.deepEqual(
      pages.map((page) => page.app.id),
      apps.map((app) => app.id),
    );
    for (const what of ["title", "description", "lead"] as const) {
      assert.equal(new Set(pages.map((page) => page[what])).size, pages.length, `two pages share a ${what}`);
      for (const page of pages)
        assert.doesNotMatch(page[what], /not built|cannot be installed|planned|the plan/, page.path);
    }
    for (const { path, title, description } of pages) {
      assert.ok(title.length <= 65, `${path}: its title is ${title.length} characters`);
      assert.ok(description.length >= 70, `${path}: its description is ${description.length} characters`);
      assert.ok(description.length <= 160, `${path}: its description is ${description.length} characters`);
    }
  });

  it("says an available app's variables, settings and backups as the catalog has them", () => {
    const neon = marketplaceAppPages(as("available")).find((page) => page.app.id === "neon");
    assert.deepEqual(neon?.rows, [
      { what: "DATABASE_URL", how: "Postgres connection URL for the linked project." },
      { what: "database", how: "Database name created on first start. neondb unless you choose another." },
      {
        what: "Backups",
        how: "To an S3 bucket of your own, when you ask or on a schedule, and restored from the one you pick.",
      },
    ]);
  });
});
