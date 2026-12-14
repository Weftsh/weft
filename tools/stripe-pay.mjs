#!/usr/bin/env node
// Pays at a Stripe Checkout session's page, in test mode, as a person does: a headless Chrome opens the link, fills
// in an address and Stripe's test card that always succeeds (4242 4242 4242 4242), and presses Pay. Used by
// tools/stripe-test.sh and the Stripe adapter's contract against test mode (decision 0125); never against a page of
// live mode, which it refuses.
//
//   node tools/stripe-pay.mjs <checkout link>
//
// It ends once the page sends the browser on, off Stripe, as it does when the payment went through; whether the
// session is complete is for the caller to ask Stripe. Chrome is CHROME_PATH's, or Playwright's own; Playwright is
// the module WEFT_PLAYWRIGHT names (playwright-core's folder), or `playwright` where Node finds it. When the page
// does not send the browser on, what it showed is kept in WEFT_STRIPE_PAY_DIR (a screenshot and its HTML).

import { randomUUID } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const link = process.argv[2] ?? "";
const host = URL.canParse(link) ? new URL(link).hostname : "";
if (host !== "checkout.stripe.com" || !new URL(link).pathname.includes("/c/pay/cs_test_")) {
  console.error(
    "usage: node tools/stripe-pay.mjs <a test-mode checkout link, https://checkout.stripe.com/c/pay/cs_test_...>",
  );
  process.exit(2);
}

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.WEFT_PLAYWRIGHT || "playwright");
const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || undefined });
const page = await browser.newPage({ locale: "en-US", viewport: { width: 1280, height: 900 } });
const said = (what) => console.log(`${new Date().toISOString()} ${what}`);

/** The first of `selectors` on the page that is visible within `ms`, or null. */
async function first(selectors, ms) {
  const any = page.locator(selectors.join(", ")).first();
  try {
    await any.waitFor({ state: "visible", timeout: ms });
  } catch {
    return null;
  }
  for (const selector of selectors) {
    const found = page.locator(selector).first();
    if (await found.isVisible()) return found;
  }
  return null;
}

async function fill(selectors, value) {
  const field = await first(selectors, 2000);
  if (field && (await field.isEditable())) {
    await field.fill(value);
    return true;
  }
  return false;
}

/** What the page showed, kept for reading when it did not send the browser on. */
async function kept(why) {
  const dir = process.env.WEFT_STRIPE_PAY_DIR || "/tmp";
  mkdirSync(dir, { recursive: true });
  const stamp = Date.now();
  await page.screenshot({ path: join(dir, `checkout-${stamp}.png`), fullPage: true }).catch(() => {});
  writeFileSync(join(dir, `checkout-${stamp}.html`), await page.content().catch(() => ""));
  console.error(`${why}: the page is kept in ${dir} as checkout-${stamp}.png and .html`);
}

// The browser leaves Stripe for the session's success URL once the payment went through.
const sentOn = page.waitForRequest(
  (request) => request.isNavigationRequest() && !new URL(request.url()).hostname.endsWith("stripe.com"),
  { timeout: 120_000 },
);
sentOn.catch(() => {});
let status = 0;
try {
  await page.goto(link, { waitUntil: "domcontentloaded", timeout: 60_000 });
  const ready = await first(["#email", "#cardNumber", '[data-testid="card-accordion-item-button"]'], 60_000);
  if (!ready) throw new Error("the checkout page showed no form to pay with");
  said(`checkout page open: ${await page.title()}`);
  if (await fill(["#email"], `weft-vendors-${randomUUID().slice(0, 8)}@example.com`)) said("email filled in");
  // Where the page offers more ways to pay than a card, the card's own part opens first.
  const card = await first(
    ['[data-testid="card-accordion-item-button"]', "#payment-method-accordion-item-title-card"],
    3000,
  );
  if (card && !(await page.locator("#cardNumber").isVisible())) {
    await card.click();
    said("chose to pay by card");
  }
  await page.locator("#cardNumber").waitFor({ state: "visible", timeout: 20_000 });
  await page.locator("#cardNumber").fill("4242 4242 4242 4242");
  await page.locator("#cardExpiry").fill("12 / 34");
  await page.locator("#cardCvc").fill("123");
  await fill(["#billingName"], "Weft Vendors");
  const country = page.locator("select#billingCountry");
  if (await country.isVisible()) await country.selectOption("US");
  await fill(["#billingPostalCode"], "10001");
  // Saving the card with Link asks for a phone number: a test pays without it.
  const save = page.locator("#enableStripePass");
  if ((await save.isVisible()) && (await save.isChecked())) await save.uncheck();
  said("test card 4242 filled in");
  const pay = await first(
    ['[data-testid="hosted-payment-submit-button"]', "button.SubmitButton", 'button[type="submit"]'],
    5000,
  );
  if (!pay) throw new Error("the checkout page showed no button to pay with");
  await pay.click();
  said("pressed Pay");
  const request = await sentOn;
  said(`sent on to ${new URL(request.url()).origin}: the payment went through`);
} catch (error) {
  await kept(error.message);
  status = 1;
}
await browser.close();
process.exit(status);
