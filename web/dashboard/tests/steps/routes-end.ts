// What a step's `page.route` or `context.route` is still doing once the scenario has ended. The browser closes under
// it, and what it does next throws ("Response has been disposed", "Target page, context or browser has been closed"),
// which failed a scenario that had passed (issue 1388). So after the last step, and before the browser closes, what
// such a handler throws no longer counts. Until then it does: one that throws during a scenario still fails it. Not
// waited for: many hold an answer back for good. For every scenario, so no step sees to it itself.

import { createBdd } from "playwright-bdd";

import { test } from "./fixtures.ts";

const { After } = createBdd(test);

After(async ({ browser }) => {
  const routed = browser.contexts().flatMap((context) => [context, ...context.pages()]);
  await Promise.all(routed.map((one) => one.unrouteAll({ behavior: "ignoreErrors" })));
});
