// The guardrails held to a page that has each fault, and to the same page without them: a check that sees nothing, or
// sees faults that are not there, fails here (specs/features/site/guardrails.feature).

import { headerLines, runTogether, smallTicks, stretchedButtons } from "@weft/guardrails";
import { expect, type Page } from "@playwright/test";

import { Then, When } from "./common";

const page = (header: string, prose: string, buttons: string) =>
  `<header style="display:flex;flex-wrap:wrap;gap:20px;width:400px">${header}</header><main>${prose}${buttons}</main>`;

/** Each as the live site had it, or as a person meant it. */
const FAULTY = page(
  `<a>Weft</a><nav><a>Docs</a></nav><a style="width:100%">Deploy</a>`,
  `<p>It listens on Weft's<code>PORT</code>, and <a href="#">the guide</a>says how. <em>Read</em><a href="#">it</a>.</p>`,
  `<button style="width:300px">Copy</button>
   <label style="display:flex;height:20px"><input type="checkbox">Keep the key</label>
   <label style="display:flex;height:20px"><span role="radio" style="width:16px;height:16px"></span>Over SSH</label>
   <input type="checkbox" aria-label="All" style="width:16px;height:16px">`,
);
const SOUND = page(
  `<a style="font-size:27px">Weft</a><nav><a>Docs</a></nav><a style="padding:10px">Deploy</a>`,
  `<p>Weft's <code>PORT</code>, the <code>ARG</code>s it declares (<a href="#">here</a>), “<em>so</em>”, and/<b>or</b>
   <a href="#">a link</a>. <strong>$5</strong>/month<br><code>npm</code><br>x</p>
   <p style="display:flex;gap:9px">Name<code>shop</code></p>`,
  `<button>Copy</button><div style="width:60px"><button>Copy the share link</button></div>
   <button style="display:none;width:300px">Copy</button><button class="fills" style="width:300px">Copy</button>
   <label style="display:flex;height:24px"><input type="checkbox">Keep the key</label>
   <label style="display:flex;height:24px"><span role="radio" style="width:16px;height:16px"></span>Over SSH
     <input type="radio" style="position:absolute;width:1px;height:1px"></label>
   <label style="display:none;height:20px"><input type="checkbox">Not shown</label>`,
);

const look = async (tab: Page) => ({
  header: await headerLines(tab),
  words: await runTogether(tab),
  buttons: await stretchedButtons(tab, ".fills"),
  ticks: await smallTicks(tab),
});

let found: Awaited<ReturnType<typeof look>> | undefined;

When(
  "a page is set with a header on two lines, words run together, a stretched button and small boxes to tick",
  async ({ page: tab }) => {
    await tab.setContent(FAULTY);
    found = await look(tab);
  },
);

Then("the guardrails name each of them", () => {
  expect(found?.header).toEqual(["Weft Docs", "Deploy"]);
  expect(found?.words).toEqual(["It listens on Weft'sPORT", "the guidesays how.", "Readit"]);
  expect(found?.buttons).toEqual([expect.stringMatching(/^"Copy" is 300px wide and needs \d\dpx$/)]);
  expect(found?.ticks).toEqual([
    expect.stringMatching(/^"Keep the key" is \d+ by 20px to tap$/),
    expect.stringMatching(/^"Over SSH" is \d+ by 20px to tap$/),
    '"All" is 16 by 16px to tap',
  ]);
});

Then("they find nothing on the same page set as it should be", async ({ page: tab }) => {
  await tab.setContent(SOUND);
  expect(await look(tab)).toEqual({ header: ["Weft Docs Deploy"], words: [], buttons: [], ticks: [] });
});
