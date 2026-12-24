// The guardrails held to a page that has each fault, and to the same page without them: a check that sees nothing, or
// sees faults that are not there, fails here (specs/features/site/guardrails.feature).

import { headerLines, runTogether, smallTargets, stretchedButtons } from "@weft/guardrails";
import { expect, type Page } from "@playwright/test";

import { Then, When } from "./common";

const page = (header: string, prose: string, buttons: string) =>
  `<header style="display:flex;flex-wrap:wrap;gap:20px;width:400px">${header}</header><main>${prose}${buttons}</main>`;

/** Each as the live site had it, or as a person meant it. */
const FAULTY = page(
  `<a>Weft</a><nav><a>Docs</a></nav><a style="width:100%">Deploy</a>`,
  `<p>It listens on Weft's<code>PORT</code>, and <a href="#">the guide</a>says how. <em>Read</em><a href="#">it</a>.</p>`,
  `<button style="width:300px;height:24px">Copy</button>
   <label style="display:flex;height:20px"><input type="checkbox">Keep the key</label>
   <label style="display:flex;height:20px"><span role="radio" style="width:16px;height:16px"></span>Over SSH</label>
   <input type="checkbox" aria-label="All" style="width:16px;height:16px">
   <button style="height:20px">Change</button><button aria-label="Close" style="width:20px;height:24px">×</button>
   <details><summary style="height:20px">Run details</summary></details>
   <p style="font:14px/20px sans-serif"><a href="#">← Projects</a></p>
   <p style="font:14px/20px sans-serif">Which of them reach each other:<br><a href="#">Networks</a> · <a href="#">Servers</a></p>
   <p style="font:14px/20px sans-serif"><a href="#">Tools</a> · Badge</p>
   <p style="font:14px/20px sans-serif">Runs on <b>Weft</b> <span>·</span> <a href="#">Change</a></p>
   <p style="display:flex;font:14px/20px sans-serif">Runs <a href="#">shop</a></p>
   <p style="font:14px/20px sans-serif">Already use Weft? <b><a href="#">Sign in</a></b>, or read <a href="#">how</a>.</p>
   <p style="font:14px/20px sans-serif">2 hours ago · by <a href="#">octocat</a> · <a href="#">main</a> it was</p>`,
);
const SOUND = page(
  `<a style="font-size:27px">Weft</a><nav><a>Docs</a></nav><a style="padding:10px">Deploy</a>`,
  `<p>Weft's <code>PORT</code>, the <code>ARG</code>s it declares (<a href="#">here</a>), “<em>so</em>”, and/<b>or</b>
   <a href="#">a link</a>. <strong>$5</strong>/month<br><code>npm</code><br>x</p>
   <p style="display:flex;gap:9px">Name<code>shop</code></p>`,
  `<button style="height:24px">Copy</button><div style="width:60px"><button>Copy the share link</button></div>
   <button style="display:none;width:300px">Copy</button><button class="fills" style="width:300px;height:24px">Copy</button>
   <label style="display:flex;height:24px"><input type="checkbox">Keep the key</label>
   <label style="display:flex;height:24px"><span role="radio" style="width:16px;height:16px"></span>Over SSH
     <input type="radio" style="position:absolute;width:1px;height:1px"></label>
   <label style="display:none;height:20px"><input type="checkbox">Not shown</label>
   <details><summary style="padding:3px 0">Run details</summary><button style="height:20px">Not open</button></details>
   <style>.card::after { content: ""; position: absolute; inset: 0 }</style>
   <p style="position:relative;padding:9px;font:14px/20px sans-serif"><a class="card" href="#">shop</a></p>
   <p><a href="#"><img alt="shop" width="40" height="40"></a></p>
   <a href="#" style="position:absolute;width:1px;height:1px;overflow:hidden">Skip to the page</a>`,
);

const look = async (tab: Page) => ({
  header: await headerLines(tab),
  words: await runTogether(tab),
  buttons: await stretchedButtons(tab, ".fills"),
  small: await smallTargets(tab),
});

let found: Awaited<ReturnType<typeof look>> | undefined;

When(
  "a page is set with a header on two lines, words run together, a stretched button and small things to tap",
  async ({ page: tab }) => {
    await tab.setContent(FAULTY);
    found = await look(tab);
  },
);

Then("the guardrails name each of them", () => {
  expect(found?.header).toEqual(["Weft Docs", "Deploy"]);
  expect(found?.words).toEqual(["It listens on Weft'sPORT", "the guidesays how.", "Readit"]);
  expect(found?.buttons).toEqual([expect.stringMatching(/^"Copy" is 300px wide and needs \d\dpx$/)]);
  expect(found?.small).toEqual([
    expect.stringMatching(/^"Keep the key" is \d+ by 20px to tap$/),
    expect.stringMatching(/^"Over SSH" is \d+ by 20px to tap$/),
    '"All" is 16 by 16px to tap',
    expect.stringMatching(/^"Change" is \d+ by 20px to tap$/),
    '"Close" is 20 by 24px to tap',
    expect.stringMatching(/^"Run details" is \d+ by 20px to tap$/),
    ...["← Projects", "Networks", "Servers", "Tools", "Change", "shop"].map((words) =>
      expect.stringMatching(new RegExp(`^"${words}" is \\d+ by (1\\d|20)px to tap$`)),
    ),
  ]);
});

Then("they find nothing on the same page set as it should be", async ({ page: tab }) => {
  await tab.setContent(SOUND);
  expect(await look(tab)).toEqual({ header: ["Weft Docs Deploy"], words: [], buttons: [], small: [] });
});
