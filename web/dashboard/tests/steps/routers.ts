// A stand-in for each server's router, as the metrics tab reads it (decision 0099): the page fetches every link the
// control plane signs straight from the browser, so the scenarios answer those fetches here, as a router does
// (CORS open to any page, the period's points held to the minutes asked), and note what was asked.

import type { Page, Route } from "@playwright/test";

export interface Totals {
  readonly requests: number;
  readonly ok: number;
  readonly redirects: number;
  readonly client_errors: number;
  readonly server_errors: number;
  readonly p50_us: number;
  readonly p95_us: number;
  readonly bytes_out: number;
}

/** What a router keeps: the steps that saw requests, the busiest routes, the slowest requests. */
export interface Kept {
  readonly points: readonly { readonly at: number; readonly totals: Totals }[];
  readonly routes: readonly { readonly route: string; readonly totals: Totals }[];
  readonly slowest: readonly {
    readonly at: number;
    readonly deployment: string;
    readonly method: string;
    readonly path: string;
    readonly status: number;
    readonly micros: number;
  }[];
}

export const NOTHING_KEPT: Kept = { points: [], routes: [], slowest: [] };

/** Where the page fetches a server's metrics: any host, with a grant and the period. */
const METRICS = "**/.weft/metrics?*";

/** The periods, in minutes, each page asked a router for. */
const asked = new WeakMap<Page, number[]>();

export function minutesAsked(page: Page): readonly number[] {
  return asked.get(page) ?? [];
}

/** `requests` all answered 200 within `p95_us`. */
export function totals(requests: number, p95_us = 8_000, serverErrors = 0): Totals {
  return {
    requests,
    ok: requests - serverErrors,
    redirects: 0,
    client_errors: 0,
    server_errors: serverErrors,
    p50_us: p95_us / 2,
    p95_us,
    bytes_out: requests * 2_048,
  };
}

/** Every router on `page` answers with what `kept` holds, within the minutes each fetch asks for. */
export async function routersKeep(page: Page, kept: Kept): Promise<void> {
  await page.unroute(METRICS);
  await page.route(METRICS, async (route: Route) => {
    const minutes = Number(new URL(route.request().url()).searchParams.get("minutes") ?? "1440");
    asked.set(page, [...minutesAsked(page), minutes]);
    const to = Date.now();
    const from = to - minutes * 60_000;
    const step = minutes > 5_400 ? 3_600_000 : minutes > 1_800 ? 900_000 : minutes > 360 ? 300_000 : 60_000;
    const json = {
      from,
      to,
      step,
      points: kept.points.filter((point) => point.at >= from - step),
      routes: kept.routes,
      slowest: kept.slowest.filter((request) => request.at >= from),
    };
    await route.fulfill({ json, headers: { "access-control-allow-origin": "*" } });
  });
}

/** Every router on `page` refuses the connection, as one the browser cannot reach. */
export async function routersDoNotAnswer(page: Page): Promise<void> {
  await page.unroute(METRICS);
  await page.route(METRICS, (route) => route.abort("connectionrefused"));
}
