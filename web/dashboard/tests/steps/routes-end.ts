// What a step's `page.route` or `context.route` is still doing once the scenario has ended. The browser closes under
// it, and what it does next throws ("Response has been disposed", "Target page, context or browser has been closed"),
// which failed a scenario that had passed (issue 1388). So after the last step, and before the browser closes, what
// such a handler throws no longer counts. Until then it does: one that throws during a scenario still fails it. Not
// waited for: many hold an answer back for good. A request still held then is never sent, but for a new tab's first load
// (../routes-off.ts): a write would reach the stand-ins, which live on into the next scenarios (issue 1409).
//
// For every scenario, so no step sees to it itself, but for two kinds of route that Playwright has already forgotten
// by then. Their handler must see to what it throws itself, if it goes on after a wait: a route with `times`, on its
// last use, and one taken off with `unroute()` while its handler is still at work.

import { createBdd } from "playwright-bdd";

import { routesOff } from "../routes-off.ts";
import { test } from "./fixtures.ts";

const { After } = createBdd(test);

After(async ({ browser }) => routesOff(browser));
