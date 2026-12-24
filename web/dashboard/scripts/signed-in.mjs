// A browser signed in to a control plane through the e2e stack's GitHub stand-in, for the scripts here that time it.

import { chromium } from "@playwright/test";

/** The browser, and a page on `login`'s projects: a member with at least one. */
export async function signedIn(base, login) {
  const browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {});
  const page = await (await browser.newContext()).newPage();
  await page.goto(`${base}/`);
  await page.getByRole("link", { name: "Continue with GitHub" }).click();
  await page.getByLabel("GitHub login").fill(login);
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByRole("list", { name: "Projects" }).waitFor();
  return { browser, page };
}
