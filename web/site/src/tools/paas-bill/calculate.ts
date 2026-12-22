// Deterministic Railway / Render / Heroku vs Weft + VPS bill comparison. Pure: no I/O.

import {
  BANDWIDTH_PER_SERVER_GB,
  HEROKU_BANDWIDTH_INCLUDED_GB,
  HEROKU_BANDWIDTH_USD_PER_GB,
  HEROKU_POSTGRES,
  HEROKU_REDIS,
  HEROKU_SEAT_USD,
  HEROKU_SERVICE,
  PROCESSES_PER_SERVER,
  RAILWAY_BANDWIDTH_INCLUDED_GB,
  RAILWAY_BANDWIDTH_USD_PER_GB,
  RAILWAY_POSTGRES,
  RAILWAY_REDIS,
  RAILWAY_SEAT_USD,
  RAILWAY_SERVICE,
  RENDER_BANDWIDTH_INCLUDED_GB,
  RENDER_BANDWIDTH_USD_PER_GB,
  RENDER_POSTGRES,
  RENDER_REDIS,
  RENDER_SEAT_USD,
  RENDER_SERVICE,
  type DataSize,
  type ServiceSize,
} from "./rates.ts";
import { weftStack } from "../common/weft-stack.ts";

export interface PaasBillInput {
  web_services: number;
  workers: number;
  service_size: ServiceSize;
  postgres: DataSize;
  redis: DataSize;
  monthly_bandwidth_gb: number;
  team_seats: number;
  server_count?: number;
}

export interface MoneyLine {
  label: string;
  amount_usd: number;
}

export interface ProviderBill {
  id: "railway" | "render" | "heroku" | "weft";
  title: string;
  total_usd: number;
  lines: MoneyLine[];
}

export interface PaasBillResult {
  railway: ProviderBill;
  render: ProviderBill;
  heroku: ProviderBill;
  weft: ProviderBill & { servers: number; droplet_rationale: string };
  cheapest_paas: "railway" | "render" | "heroku";
  savings_vs_cheapest: { monthly_usd: number; annual_usd: number; percent: number };
  rates_note: string;
}

function roundCents(n: number): number {
  return Math.round(n * 100) / 100;
}

function dataLine(
  kind: "Postgres" | "Redis",
  size: DataSize,
  table: Record<Exclude<DataSize, "none">, number>,
): MoneyLine | null {
  if (size === "none") return null;
  return { label: `${kind} (${size})`, amount_usd: roundCents(table[size]) };
}

function bandwidthLine(gb: number, included: number, perGb: number): MoneyLine {
  const over = Math.max(0, gb - included);
  return {
    label: over > 0 ? `Bandwidth overage (${over} GB)` : "Bandwidth (within included)",
    amount_usd: roundCents(over * perGb),
  };
}

function providerBill(
  id: "railway" | "render" | "heroku",
  title: string,
  input: PaasBillInput,
  service: Record<ServiceSize, number>,
  postgres: Record<Exclude<DataSize, "none">, number>,
  redis: Record<Exclude<DataSize, "none">, number>,
  seatUsd: number,
  bwIncluded: number,
  bwPerGb: number,
): ProviderBill {
  const unit = service[input.service_size];
  const webUsd = roundCents(input.web_services * unit);
  const workerUsd = roundCents(input.workers * unit);
  const seatsUsd = roundCents(Math.max(0, input.team_seats) * seatUsd);
  const pg = dataLine("Postgres", input.postgres, postgres);
  const rd = dataLine("Redis", input.redis, redis);
  const bw = bandwidthLine(input.monthly_bandwidth_gb, bwIncluded, bwPerGb);
  const lines: MoneyLine[] = [
    {
      label: `${input.web_services} web × ${input.service_size} @ $${unit}`,
      amount_usd: webUsd,
    },
    {
      label: `${input.workers} worker${input.workers === 1 ? "" : "s"} × ${input.service_size} @ $${unit}`,
      amount_usd: workerUsd,
    },
  ];
  if (pg) lines.push(pg);
  if (rd) lines.push(rd);
  lines.push(bw);
  lines.push({
    label: `${input.team_seats} seat${input.team_seats === 1 ? "" : "s"} × $${seatUsd}`,
    amount_usd: seatsUsd,
  });
  const total_usd = roundCents(lines.reduce((sum, line) => sum + line.amount_usd, 0));
  return { id, title, total_usd, lines };
}

/** How many s-2vcpu-4gb droplets the workload wants when the caller does not override. */
export function recommendServers(input: PaasBillInput): { count: number; rationale: string } {
  if (input.server_count !== undefined) {
    const count = Math.max(1, input.server_count);
    return {
      count,
      rationale: `Using your override of ${count} server${count === 1 ? "" : "s"}.`,
    };
  }
  const processes = Math.max(1, input.web_services + input.workers);
  const byProcess = Math.max(1, Math.ceil(processes / PROCESSES_PER_SERVER));
  const byBandwidth = Math.max(1, Math.ceil(input.monthly_bandwidth_gb / BANDWIDTH_PER_SERVER_GB) || 1);
  const count = Math.max(1, byProcess, byBandwidth);
  if (count === 1) {
    return {
      count,
      rationale: `1 server covers up to ${PROCESSES_PER_SERVER} processes and ${BANDWIDTH_PER_SERVER_GB} GB egress.`,
    };
  }
  const reasons: string[] = [];
  if (byProcess > 1) {
    reasons.push(`${processes} processes need ${byProcess} (≤${PROCESSES_PER_SERVER} each)`);
  }
  if (byBandwidth > 1) {
    reasons.push(`${input.monthly_bandwidth_gb} GB egress needs ${byBandwidth}`);
  }
  return {
    count,
    rationale: `${count} servers: ${reasons.join("; ") || "workload size"}.`,
  };
}

/** Compare one month of Railway, Render and Heroku to Weft hosted plus DigitalOcean at list price. */
export function calculatePaasBill(input: PaasBillInput): PaasBillResult {
  const railway = providerBill(
    "railway",
    "Railway",
    input,
    RAILWAY_SERVICE,
    RAILWAY_POSTGRES,
    RAILWAY_REDIS,
    RAILWAY_SEAT_USD,
    RAILWAY_BANDWIDTH_INCLUDED_GB,
    RAILWAY_BANDWIDTH_USD_PER_GB,
  );
  const render = providerBill(
    "render",
    "Render",
    input,
    RENDER_SERVICE,
    RENDER_POSTGRES,
    RENDER_REDIS,
    RENDER_SEAT_USD,
    RENDER_BANDWIDTH_INCLUDED_GB,
    RENDER_BANDWIDTH_USD_PER_GB,
  );
  const heroku = providerBill(
    "heroku",
    "Heroku",
    input,
    HEROKU_SERVICE,
    HEROKU_POSTGRES,
    HEROKU_REDIS,
    HEROKU_SEAT_USD,
    HEROKU_BANDWIDTH_INCLUDED_GB,
    HEROKU_BANDWIDTH_USD_PER_GB,
  );

  const { count: servers, rationale } = recommendServers(input);
  const stack = weftStack(servers);
  const weft: PaasBillResult["weft"] = {
    id: "weft",
    title: "Weft + VPS",
    total_usd: stack.total_usd,
    lines: stack.lines,
    servers,
    droplet_rationale: rationale,
  };

  const paas = [
    { id: "railway" as const, total: railway.total_usd },
    { id: "render" as const, total: render.total_usd },
    { id: "heroku" as const, total: heroku.total_usd },
  ];
  paas.sort((a, b) => a.total - b.total);
  const cheapest = paas[0]!;
  const monthly = roundCents(cheapest.total - weft.total_usd);
  const percent = cheapest.total > 0 ? roundCents((monthly / cheapest.total) * 100) : 0;

  return {
    railway,
    render,
    heroku,
    weft,
    cheapest_paas: cheapest.id,
    savings_vs_cheapest: {
      monthly_usd: monthly,
      annual_usd: roundCents(monthly * 12),
      percent,
    },
    rates_note:
      "Simplified always-on list estimates for Railway, Render and Heroku (web/worker tiers, managed data, egress, seats) vs Weft $5/mo for 2 servers + $3/extra and DigitalOcean s-2vcpu-4gb at list price. Not a quote.",
  };
}
