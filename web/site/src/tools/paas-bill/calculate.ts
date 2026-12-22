// The same apps for a month on Railway, on Render, on Heroku, and on a server of one's own with Weft. Every column pays
// for all that is asked for: a database is on Weft's side too, at the price of the vendor beside its server, because
// Weft runs none. What a price does not say (how much of a server an app really uses) is a guess the visitor picks.

import { platformUsd } from "../common/weft-stack.ts";
import {
  DIGITALOCEAN_DATA,
  DROPLET_TRAFFIC_GB,
  HEROKU,
  HEROKU_TRAFFIC_GB,
  RAILWAY,
  RENDER,
  RENDER_TRAFFIC_GB,
} from "./rates.ts";
import { WEFT_BASE_USD, WEFT_EXTRA_SERVER_USD, WEFT_INCLUDED_SERVERS } from "../vercel-savings/rates.ts";

/** What one app uses on average through a month, which is what Railway counts and what a server has to have. */
export const LOADS = {
  quiet: { memoryMb: 256, cpu: 0.02, says: "256 MB and 2% of a CPU" },
  steady: { memoryMb: 384, cpu: 0.1, says: "384 MB and 10% of a CPU" },
  busy: { memoryMb: 512, cpu: 0.4, says: "512 MB and 40% of a CPU" },
} as const;
export type Load = keyof typeof LOADS;

/** What the database and the cache are taken to hold, and what they are taken to use where use is counted. */
export const POSTGRES_GB = 5;
export const REDIS_MB = 50;
const DATA_MEMORY_GB = { postgres: 0.25, redis: 0.125 } as const;

/** The most Weft gives a production app, and what it keeps free on a server (4 GB, 2 CPUs) for itself. */
const APP_MB = 512;
const SERVER_MB = 4_096;
/** Of its two CPUs, so that a busy hour has somewhere to go. */
const CPU_PER_SERVER = 1.5;

export interface Asked {
  web: number;
  workers: number;
  load: Load;
  /** More than one person. */
  team: boolean;
  postgres: boolean;
  redis: boolean;
  trafficGb: number;
  serverUsd: number;
}

export const MOST = { apps: 12, trafficGb: HEROKU_TRAFFIC_GB, serverUsd: 1_000 } as const;

export const COLUMNS = ["railway", "render", "heroku", "weft"] as const;
export type Column = (typeof COLUMNS)[number];
export type Row = { label: string } & Record<Column, number>;

export interface Bill {
  rows: Row[];
  total: Record<Column, number>;
  servers: number;
  /** How many of these apps one server holds. */
  perServer: number;
  /** The cheapest of the three that are not Weft, and what Weft costs less than it: below zero where it costs more. */
  cheapest: Exclude<Column, "weft">;
  less: number;
  /** What each column is made of, in words. */
  how: Record<Column, string>;
}

const cents = (usd: number) => Math.round(usd * 100) / 100;
const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** How many apps as busy as `load` one server holds: by the memory each may take, or by the CPU they take together. */
export function appsPerServer(load: Load): number {
  return Math.min(Math.floor((SERVER_MB - APP_MB) / APP_MB), Math.floor(CPU_PER_SERVER / LOADS[load].cpu));
}

function railwayUse(memoryGb: number, cpu: number): number {
  return cents(memoryGb * RAILWAY.memoryGb.usd + cpu * RAILWAY.cpu.usd);
}

export function monthlyBill(asked: Asked): Bill {
  const { load, team, postgres, redis, trafficGb } = asked;
  const apps = asked.web + asked.workers;
  const { memoryMb, cpu, says } = LOADS[load];
  const perServer = appsPerServer(load);
  const servers = Math.ceil(apps / perServer);
  const railway = team ? RAILWAY.pro.usd : RAILWAY.hobby.usd;
  const free = team ? RENDER_TRAFFIC_GB.pro : RENDER_TRAFFIC_GB.hobby;

  const rows: Row[] = [
    {
      label: "The plan",
      railway,
      render: team ? RENDER.pro.usd : RENDER.hobby.usd,
      heroku: 0,
      weft: platformUsd(servers),
    },
    {
      label: `${count(apps, "app")}, or their ${servers === 1 ? "server" : "servers"}`,
      railway: cents(apps * railwayUse(memoryMb / 1_024, cpu)),
      render: apps * RENDER.app.usd,
      heroku: apps * HEROKU.app.usd,
      weft: cents(servers * asked.serverUsd),
    },
  ];
  if (postgres) {
    rows.push({
      label: `Postgres, ${POSTGRES_GB} GB`,
      railway: cents(railwayUse(DATA_MEMORY_GB.postgres, 0.02) + POSTGRES_GB * RAILWAY.volumeGb.usd),
      render: cents(RENDER.postgres.usd + POSTGRES_GB * RENDER.postgresGb.usd),
      heroku: HEROKU.postgres.usd,
      weft: DIGITALOCEAN_DATA.postgres.usd,
    });
  }
  if (redis) {
    rows.push({
      label: `Redis, ${REDIS_MB} MB`,
      railway: railwayUse(DATA_MEMORY_GB.redis, 0.02),
      render: RENDER.redis.usd,
      heroku: HEROKU.redis.usd,
      weft: DIGITALOCEAN_DATA.redis.usd,
    });
  }
  rows.push({
    label: `${trafficGb.toLocaleString("en-US")} GB sent out`,
    railway: cents(trafficGb * RAILWAY.trafficGb.usd),
    render: cents(Math.max(0, trafficGb - free) * RENDER.trafficGb.usd),
    heroku: 0,
    weft: 0,
  });
  // The use a Railway plan has in it comes off what was used, never off the plan.
  const used = rows.slice(1).reduce((sum, row) => sum + row.railway, 0);
  rows.push({
    label: "Use the plan includes",
    railway: -cents(Math.min(railway, used)),
    render: 0,
    heroku: 0,
    weft: 0,
  });

  const total = Object.fromEntries(
    COLUMNS.map((column) => [column, cents(rows.reduce((sum, row) => sum + row[column], 0))]),
  ) as Record<Column, number>;
  const [first, ...others] = ["railway", "render", "heroku"] as const;
  const cheapest = others.reduce<Exclude<Column, "weft">>((a, b) => (total[b] < total[a] ? b : a), first);
  const both = postgres && redis;
  const data = both
    ? "these are DigitalOcean's, with 1 GB of memory each"
    : "this one is DigitalOcean's, with 1 GB of memory";
  return {
    rows,
    total,
    servers,
    perServer,
    cheapest,
    less: cents(total[cheapest] - total.weft),
    how: {
      railway:
        `The ${team ? "Pro" : "Hobby"} plan, with $${railway} of use in it. It counts what each app uses: here, ` +
        `${says} on average. $${RAILWAY.memoryGb.usd} for a GB of memory, $${RAILWAY.cpu.usd} for a CPU, ` +
        `$${RAILWAY.volumeGb.usd} for a GB kept and $${RAILWAY.trafficGb.usd.toFixed(2)} for a GB sent out.`,
      render:
        `The ${team ? "Pro" : "Hobby"} plan, with ${free} GB of traffic in it and $${RENDER.trafficGb.usd} for each GB ` +
        `more. $${RENDER.app.usd} for each app, with half a CPU and 512 MB.`,
      heroku: `No plan. A Basic dyno for each app, with 512 MB, at $${HEROKU.app.usd}. Traffic is not billed up to 2 TB an app.`,
      weft:
        `${count(servers, "server")} with 4 GB and 2 CPUs. One holds up to ${perServer} apps this busy. Weft is ` +
        `$${WEFT_BASE_USD} with ${WEFT_INCLUDED_SERVERS} servers in it, and $${WEFT_EXTRA_SERVER_USD} for each one more.` +
        `${postgres || redis ? ` It runs no databases: ${data}.` : ""} DigitalOcean's server comes with ` +
        `${DROPLET_TRAFFIC_GB.toLocaleString("en-US")} GB of traffic.`,
    },
  };
}
