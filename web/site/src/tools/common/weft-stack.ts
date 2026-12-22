// Shared Weft hosted + DigitalOcean droplet line items for bill calculators.

import {
  DO_DROPLET_SLUG,
  DO_DROPLET_USD,
  WEFT_BASE_USD,
  WEFT_EXTRA_SERVER_USD,
  WEFT_INCLUDED_SERVERS,
} from "../vercel-savings/rates.ts";

export interface StackLine {
  label: string;
  amount_usd: number;
}

export interface WeftStack {
  platform_usd: number;
  droplet_total_usd: number;
  total_usd: number;
  lines: StackLine[];
}

function roundCents(n: number): number {
  return Math.round(n * 100) / 100;
}

/** What Weft hosted costs a month for `servers`. */
export function platformUsd(servers: number): number {
  return WEFT_BASE_USD + Math.max(0, servers - WEFT_INCLUDED_SERVERS) * WEFT_EXTRA_SERVER_USD;
}

/** Line items for Weft hosted ($5 / 2 servers + $3 extra) plus DigitalOcean droplets at list price. */
export function weftStack(servers: number): WeftStack {
  const count = Math.max(1, servers);
  const platform = roundCents(platformUsd(count));
  const droplet = roundCents(count * DO_DROPLET_USD);
  const lines: StackLine[] = [
    {
      label:
        count <= WEFT_INCLUDED_SERVERS
          ? `Weft hosted (${WEFT_INCLUDED_SERVERS} servers included)`
          : `Weft hosted (base + ${count - WEFT_INCLUDED_SERVERS} extra × $${WEFT_EXTRA_SERVER_USD})`,
      amount_usd: platform,
    },
    {
      label: `${count} × DigitalOcean ${DO_DROPLET_SLUG} @ $${DO_DROPLET_USD}/mo`,
      amount_usd: droplet,
    },
  ];
  return {
    platform_usd: platform,
    droplet_total_usd: droplet,
    total_usd: roundCents(platform + droplet),
    lines,
  };
}
