import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { appsPerServer, COLUMNS, monthlyBill, type Asked, type Load } from "./calculate.ts";
import * as rates from "./rates.ts";
import { DO_DROPLET_USD, WEFT_BASE_USD, WEFT_EXTRA_SERVER_USD } from "../vercel-savings/rates.ts";

const ASKED: Asked = {
  web: 4,
  workers: 3,
  load: "steady",
  team: true,
  postgres: true,
  redis: false,
  trafficGb: 100,
  serverUsd: DO_DROPLET_USD,
};
const row = (asked: Partial<Asked>, label: string) =>
  monthlyBill({ ...ASKED, ...asked }).rows.find((held) => held.label.includes(label));

describe("a month of the same apps on four sides", () => {
  it("adds up, every line of it, on each side", () => {
    const { rows, total, less, cheapest } = monthlyBill(ASKED);
    // By hand. Railway: 20 + 7 x (0.375 x 10 + 0.1 x 20) + (0.25 x 10 + 0.02 x 20 + 5 x 0.15) + 100 x 0.05 - 20.
    // Render: 25 + 7 x 7 + (6 + 5 x 0.30) + (100 - 25) x 0.15. Heroku: 7 x 7 + 9. Weft: 5 + 24 + 15.15.
    assert.deepEqual(total, { railway: 48.9, render: 92.75, heroku: 58, weft: 44.15 });
    for (const column of COLUMNS) {
      const sum = rows.reduce((so, held) => so + held[column], 0);
      assert.equal(Math.round(sum * 100) / 100, total[column], column);
    }
    assert.deepEqual([cheapest, less], ["railway", 4.75]);
  });

  it("puts a database and a cache on Weft's side where they are on the others'", () => {
    for (const [ask, label] of [
      ["postgres", "Postgres"],
      ["redis", "Redis"],
    ] as const) {
      assert.equal(row({ postgres: false, redis: false }, label), undefined);
      const held = row({ [ask]: true }, label);
      for (const column of COLUMNS) assert.ok((held?.[column] ?? 0) > 0, `${label} on ${column}`);
    }
    assert.match(monthlyBill(ASKED).how.weft, /runs no databases: this one is DigitalOcean's/);
  });

  it("moves Weft's side with how much runs, as it moves the others'", () => {
    assert.equal(monthlyBill(ASKED).servers, 1);
    assert.equal(monthlyBill({ ...ASKED, web: 5 }).servers, 2, "an eighth app of 512 MB finds no room in 4 GB");
    assert.equal(appsPerServer("busy"), 3);
    const busy = monthlyBill({ ...ASKED, load: "busy" });
    assert.equal(busy.servers, 3);
    assert.equal(busy.rows[0]?.weft, WEFT_BASE_USD + WEFT_EXTRA_SERVER_USD);
    assert.equal(busy.rows[1]?.weft, 3 * DO_DROPLET_USD);
  });

  it("says that one of the others costs less for one or two small apps, as the page does", () => {
    for (const [web, workers] of [
      [1, 0],
      [1, 1],
      [2, 0],
    ] as const) {
      for (const load of ["quiet", "steady", "busy"] as Load[]) {
        for (const team of [true, false]) {
          for (const postgres of [true, false]) {
            for (const redis of [true, false]) {
              const { less } = monthlyBill({ ...ASKED, web, workers, load, team, postgres, redis });
              assert.ok(less < 0, JSON.stringify({ web, workers, load, team, postgres, redis, less }));
            }
          }
        }
      }
    }
  });

  it("takes Railway's included use off what was used, and never off the plan", () => {
    const alone = { web: 1, workers: 0, load: "quiet", team: false, postgres: false, trafficGb: 0 } as const;
    assert.equal(monthlyBill({ ...ASKED, ...alone }).total.railway, 5);
    assert.equal(monthlyBill({ ...ASKED, ...alone, team: true }).total.railway, 20);
  });
});

describe("the prices of others", () => {
  it("each say the page of their vendor's own they were read from", () => {
    const vendors = [
      [rates.RAILWAY, "railway.com"],
      [rates.RENDER, "render.com"],
      [rates.HEROKU, "heroku.com"],
      [rates.DIGITALOCEAN_DATA, "digitalocean.com"],
    ] as const;
    for (const [prices, vendor] of vendors) {
      for (const [name, { usd, from }] of Object.entries(prices)) {
        assert.ok(new URL(from).hostname.endsWith(vendor), `${vendor} ${name}: ${from}`);
        assert.ok(from.startsWith("https://") && usd >= 0);
      }
    }
    assert.match(rates.READ, /^\d{1,2} [A-Z][a-z]+ 20\d\d$/);
  });

  it("hold no price for a seat: none of the three charges for one", () => {
    const names = [rates.RAILWAY, rates.RENDER, rates.HEROKU].flatMap((prices) => Object.keys(prices));
    assert.ok(names.every((name) => !/seat|member/i.test(name)));
  });
});
