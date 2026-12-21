// Deterministic Vercel Pro vs Weft + DigitalOcean bill comparison. Pure: no I/O.

import {
  BANDWIDTH_PER_SERVER_GB,
  DO_DROPLET_SLUG,
  DO_DROPLET_USD,
  GB_HOURS_PER_SERVER,
  VERCEL_BANDWIDTH_INCLUDED_GB,
  VERCEL_BANDWIDTH_OVERAGE_USD_PER_GB,
  VERCEL_BUILD_USD_PER_MINUTE,
  VERCEL_GB_HOUR_USD,
  VERCEL_IMAGE_INCLUDED,
  VERCEL_IMAGE_USD_PER_THOUSAND,
  VERCEL_INVOCATION_USD_PER_MILLION,
  VERCEL_SEAT_USD,
  VERCEL_USAGE_CREDIT_USD,
  WEFT_BASE_USD,
  WEFT_EXTRA_SERVER_USD,
  WEFT_INCLUDED_SERVERS,
} from "./rates.ts";
import type { MoneyLine, NormalizedInput, VercelSavingsResult } from "./schema.ts";

function roundCents(n: number): number {
  return Math.round(n * 100) / 100;
}

/** How many s-2vcpu-4gb droplets the load wants when the caller does not override. */
export function recommendServers(input: NormalizedInput): { count: number; rationale: string } {
  if (input.server_count !== undefined) {
    return {
      count: input.server_count,
      rationale: `Caller set server_count=${input.server_count}.`,
    };
  }
  const byBandwidth = Math.max(1, Math.ceil(input.monthly_bandwidth_gb / BANDWIDTH_PER_SERVER_GB) || 1);
  const byCompute = Math.max(1, Math.ceil(input.function_gb_hours / GB_HOURS_PER_SERVER) || 1);
  const count = Math.max(1, byBandwidth, byCompute);
  return {
    count,
    rationale: `Sized from max(1, ceil(bandwidth/${BANDWIDTH_PER_SERVER_GB}GB), ceil(gb-hours/${GB_HOURS_PER_SERVER})) → ${count}.`,
  };
}

function weftPlatformUsd(servers: number): number {
  return WEFT_BASE_USD + Math.max(0, servers - WEFT_INCLUDED_SERVERS) * WEFT_EXTRA_SERVER_USD;
}

/** Compare one month of Vercel Pro usage to Weft hosted plus DigitalOcean droplets at list price. */
export function calculateVercelSavings(raw: NormalizedInput): VercelSavingsResult {
  const seatsUsd = raw.team_seats * VERCEL_SEAT_USD;
  const bandwidthUsd =
    Math.max(0, raw.monthly_bandwidth_gb - VERCEL_BANDWIDTH_INCLUDED_GB) * VERCEL_BANDWIDTH_OVERAGE_USD_PER_GB;
  const computeRaw =
    raw.function_gb_hours * VERCEL_GB_HOUR_USD +
    (raw.function_invocations / 1_000_000) * VERCEL_INVOCATION_USD_PER_MILLION;
  const imagesRaw =
    (Math.max(0, raw.image_optimizations - VERCEL_IMAGE_INCLUDED) / 1_000) * VERCEL_IMAGE_USD_PER_THOUSAND;
  const buildsRaw = raw.build_minutes * VERCEL_BUILD_USD_PER_MINUTE;
  const usageBeforeCredit = computeRaw + imagesRaw + buildsRaw;
  const credit = Math.min(VERCEL_USAGE_CREDIT_USD, usageBeforeCredit);
  const afterCredit = usageBeforeCredit - credit;
  const scale = usageBeforeCredit > 0 ? afterCredit / usageBeforeCredit : 0;
  const computeUsd = roundCents(computeRaw * scale);
  const imagesUsd = roundCents(imagesRaw * scale);
  const buildsUsd = roundCents(buildsRaw * scale);
  const bandwidthRounded = roundCents(bandwidthUsd);
  const seatsRounded = roundCents(seatsUsd);
  const vercelTotal = roundCents(seatsRounded + bandwidthRounded + computeUsd + imagesUsd + buildsUsd);

  const vercelLines: MoneyLine[] = [
    {
      label: `${raw.team_seats} Pro seat${raw.team_seats === 1 ? "" : "s"} × $${VERCEL_SEAT_USD}`,
      amount_usd: seatsRounded,
    },
    {
      label: `Bandwidth overage (${Math.max(0, raw.monthly_bandwidth_gb - VERCEL_BANDWIDTH_INCLUDED_GB)} GB)`,
      amount_usd: bandwidthRounded,
    },
    { label: "Functions (GB-hours + invocations, after credit)", amount_usd: computeUsd },
    { label: "Image Optimization (after credit)", amount_usd: imagesUsd },
    { label: "Build minutes (after credit)", amount_usd: buildsUsd },
  ];

  const { count: servers, rationale } = recommendServers(raw);
  const platformUsd = roundCents(weftPlatformUsd(servers));
  const dropletTotal = roundCents(servers * DO_DROPLET_USD);
  const weftTotal = roundCents(platformUsd + dropletTotal);
  const weftLines: MoneyLine[] = [
    {
      label:
        servers <= WEFT_INCLUDED_SERVERS
          ? `Weft hosted (${WEFT_INCLUDED_SERVERS} servers included)`
          : `Weft hosted (base + ${servers - WEFT_INCLUDED_SERVERS} extra × $${WEFT_EXTRA_SERVER_USD})`,
      amount_usd: platformUsd,
    },
    {
      label: `${servers} × DigitalOcean ${DO_DROPLET_SLUG} @ $${DO_DROPLET_USD}/mo`,
      amount_usd: dropletTotal,
    },
  ];

  const monthly = roundCents(vercelTotal - weftTotal);
  const percent = vercelTotal > 0 ? roundCents((monthly / vercelTotal) * 100) : 0;

  return {
    input: raw,
    vercel: {
      seats_usd: seatsRounded,
      bandwidth_usd: bandwidthRounded,
      compute_usd: computeUsd,
      images_usd: imagesUsd,
      builds_usd: buildsUsd,
      usage_credit_applied_usd: roundCents(credit),
      total_usd: vercelTotal,
      lines: vercelLines,
    },
    weft: {
      platform_usd: platformUsd,
      servers,
      droplet: {
        slug: DO_DROPLET_SLUG,
        count: servers,
        unit_usd: DO_DROPLET_USD,
        total_usd: dropletTotal,
        rationale,
      },
      total_usd: weftTotal,
      lines: weftLines,
    },
    savings: {
      monthly_usd: monthly,
      annual_usd: roundCents(monthly * 12),
      percent,
    },
    rates_note:
      "Vercel Pro public rates (seat, Flat Rate CDN 1 TB, Fast Data Transfer overage, Fluid compute, images, $20 usage credit) vs Weft $5/mo for 2 servers + $3/extra and DigitalOcean s-2vcpu-4gb at list price.",
  };
}
