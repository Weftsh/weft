// Every page the site serves, for the scenarios that visit each: the site's own list, and each marketplace app that has
// a page of its own. The catalog is read as a file: Playwright does not take Astro's JSON import.

import { readFileSync } from "node:fs";

import { PAGES, type Page } from "../src/content";
import { marketplaceAppPages } from "../src/content-marketplace-details";
import type { MarketplaceCatalog } from "../src/data/marketplace";

export const catalog = JSON.parse(
  readFileSync(new URL("../src/data/marketplace-catalog.json", import.meta.url), "utf8"),
) as MarketplaceCatalog;

export const APP_PAGES = marketplaceAppPages(catalog.apps);
export const SITE_PAGES: readonly Page[] = [...Object.values(PAGES), ...APP_PAGES];
