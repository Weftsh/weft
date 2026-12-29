import assert from "node:assert/strict";
import { test } from "node:test";

import {
  dismissWorthNext,
  firstRunOf,
  showFirstRun,
  showWorthNext,
  skipFirstRun,
  worthDoing,
  type FirstRunState,
} from "./first-run.ts";

const me = { login: "octocat", operator: false };
const empty: FirstRunState = { step: "server", live: false, hasServer: false, hasProject: false };

function memory(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (k) => map.get(k) ?? null,
    key: (i) => [...map.keys()][i] ?? null,
    removeItem: (k) => {
      map.delete(k);
    },
    setItem: (k, v) => {
      map.set(k, v);
    },
  };
}

test("firstRunOf walks server → repo → deploy → live from real lists", () => {
  assert.equal(firstRunOf([], []).step, "server");
  assert.equal(firstRunOf([{ id: "srv_1" } as never], []).step, "repo");
  assert.equal(
    firstRunOf([{ id: "srv_1" } as never], [{ name: "shop", production: undefined } as never]).step,
    "deploy",
  );
  assert.equal(
    firstRunOf([{ id: "srv_1" } as never], [{ name: "shop", production: { id: "d1" } } as never]).step,
    "live",
  );
  assert.equal(
    firstRunOf(
      [{ id: "srv_1" } as never],
      [{ name: "shop", production: { id: "d1" }, taken_down: { said: "x" } } as never],
    ).live,
    false,
  );
});

test("a team that stopped its one live app is still past its first run", () => {
  const stopped = { name: "shop", production: { id: "d1" }, stopped: { state: "stopped" } } as never;
  assert.deepEqual(
    firstRunOf([{ id: "srv_1" } as never], [stopped]),
    firstRunOf([{ id: "srv_1" } as never], [{ name: "shop", production: { id: "d1" } } as never]),
  );
  assert.equal(showFirstRun(firstRunOf([{ id: "srv_1" } as never], [stopped]), me, memory()), false);
});

test("until the servers have answered no step is next, and which card is due is known all the same", () => {
  const live = { name: "shop", production: { id: "d1" } } as never;
  assert.deepEqual(firstRunOf(undefined, []), { live: false, hasProject: false });
  assert.deepEqual(firstRunOf(undefined, [live]), { live: true, hasProject: true });
  assert.equal(showFirstRun(firstRunOf(undefined, []), me, memory()), true);
  assert.equal(showWorthNext(firstRunOf(undefined, [live]), me, memory()), true);
});

test("skipFirstRun hides the guided card until a live project would replace it", () => {
  const storage = memory();
  assert.equal(showFirstRun(empty, me, storage), true);
  skipFirstRun(me, storage);
  assert.equal(showFirstRun(empty, me, storage), false);
  assert.equal(showFirstRun({ ...empty, live: true }, me, storage), false);
});

test("worth doing next shows only once live, and dismiss sticks per login", () => {
  const storage = memory();
  const live = { ...empty, live: true, step: "live" as const };
  assert.equal(showWorthNext(empty, me, storage), false);
  assert.equal(showWorthNext(live, me, storage), true);
  dismissWorthNext(me, storage);
  assert.equal(showWorthNext(live, me, storage), false);
  assert.equal(showWorthNext(live, { login: "monalisa", operator: false }, storage), true);
});

const APPS = "weft.example";
/** A project in production at the address Weft gave it, but for what `other` says. */
const project = (name: string, other: object = {}) =>
  ({ name, url: `https://${name}-ab12.${APPS}`, production: { id: "d1" }, ...other }) as never;
const titles = (projects: readonly never[], appsDomain: string | undefined) =>
  worthDoing(projects, appsDomain).map(({ title }) => title);
const DOMAIN = "Add a custom domain";
const FREEZE = "Freeze production when idle";
const INVITE = "Invite a teammate";

test("what is worth doing next leads to the first project it can be done for, and to the team's members", () => {
  const down = project("down", { taken_down: { said: "x" } });
  const projects = [
    project("new", { production: undefined }),
    down,
    project("inner", { private: true }),
    project("shop"),
  ];
  assert.deepEqual(worthDoing([...projects, project("blog")], APPS), [
    { title: DOMAIN, href: "/project/?name=shop&tab=domains" },
    { title: FREEZE, href: "/project/?name=inner&tab=settings" },
    { title: INVITE, href: "/team/?tab=members" },
  ]);
});

test("what is worth doing next passes over a live project that answers no visitors", () => {
  // Decision 0206: its address answers 404, and it never freezes.
  const jobs = project("jobs", { worker_only: true });
  const mailer = project("mailer", { production: { id: "d1", running: { site: { kind: "files" }, no_site: true } } });
  const inner = project("inner", { private: true });
  assert.deepEqual(worthDoing([jobs, mailer, inner, project("shop")], APPS), [
    { title: DOMAIN, href: "/project/?name=shop&tab=domains" },
    { title: FREEZE, href: "/project/?name=inner&tab=settings" },
    { title: INVITE, href: "/team/?tab=members" },
  ]);
  assert.deepEqual(titles([jobs, mailer], APPS), [INVITE]);
  assert.deepEqual(titles([jobs, mailer, inner], APPS), [FREEZE, INVITE]);
  // It is live all the same, and what it has already is not asked for again.
  assert.equal(firstRunOf([{ id: "srv_1" } as never], [jobs]).step, "live");
  const named = project("named", { worker_only: true, url: "https://jobs.example" });
  assert.deepEqual(titles([named, project("shop")], APPS), [FREEZE, INVITE]);
});

test("freezing production is worth doing only where a web process runs, and a static site still gets a domain", () => {
  // The router freezes only an app with a web process (`freeze_idle_apps` in bins/router/src/state.rs).
  const runs = (running: object) => project("site", { production: { id: "d1", running } });
  const cron = { path: "/tick", schedule: "0 3 * * *" };
  const worker = { name: "mail", command: "node mail.js" };
  const domain = { title: DOMAIN, href: "/project/?name=site&tab=domains" };
  const invite = { title: INVITE, href: "/team/?tab=members" };
  for (const running of [
    { site: { kind: "files", directory: "out" } },
    { site: { kind: "files" }, functions: [] },
    { site: { kind: "files" }, crons: [cron], workers: [worker] },
    { site: { kind: "output" } },
    { site: { kind: "output" }, functions: [], crons: [cron] },
  ]) {
    const said = JSON.stringify(running);
    const freeze = { title: FREEZE, href: "/project/?name=shop&tab=settings" };
    assert.deepEqual(worthDoing([runs(running), project("shop")], APPS), [domain, freeze, invite], said);
    assert.deepEqual(worthDoing([runs(running)], APPS), [domain, invite], said);
  }
  for (const running of [
    { site: { kind: "files" }, functions: ["api/hello"] },
    { site: { kind: "output" }, functions: ["fn"] },
    { site: { kind: "server", command: "node server.js" } },
    { site: { kind: "image", dockerfile: "Dockerfile" } },
    undefined,
  ]) {
    const freeze = { title: FREEZE, href: "/project/?name=site&tab=settings" };
    const site = running ? runs(running) : project("site");
    assert.deepEqual(worthDoing([site, project("shop")], APPS), [domain, freeze, invite], JSON.stringify(running));
  }
});

test("a custom domain is not worth adding once a project answers at one, or while none in public is live", () => {
  const own = project("own", { url: "https://shop.example" });
  assert.deepEqual(titles([project("shop"), own], APPS), [FREEZE, INVITE]);
  assert.deepEqual(titles([project("shop"), project("near", { url: `https://not${APPS}` })], APPS), [FREEZE, INVITE]);
  assert.deepEqual(titles([project("inner", { private: true })], APPS), [FREEZE, INVITE]);
  // A private one's address is no domain of the team's own.
  const inner = project("inner", { private: true, url: "http://inner.internal" });
  assert.deepEqual(titles([project("shop"), inner], APPS), [DOMAIN, FREEZE, INVITE]);
});

test("a custom domain stays listed where the control plane does not say its own", () => {
  const own = project("own", { url: "https://shop.example" });
  assert.deepEqual(titles([own], undefined), [DOMAIN, FREEZE, INVITE]);
});

test("freezing production is not worth doing once a project does it, and is while only previews freeze", () => {
  const previews = project("shop", { freeze: { previews: "30", production: "never", previews_after_minutes: 30 } });
  assert.deepEqual(titles([previews], APPS), [DOMAIN, FREEZE, INVITE]);
  const both = project("blog", { freeze: { previews: "never", production: "30", production_after_minutes: 30 } });
  assert.deepEqual(titles([previews, both], APPS), [DOMAIN, INVITE]);
});
