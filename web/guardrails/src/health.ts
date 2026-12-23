// Collects console errors, uncaught page errors, and 4xx/5xx XHR/fetch responses for a page (WEF-84).

import type { Page, Response } from "@playwright/test";

export interface PageHealthOptions {
  /** Status codes that a negative-path test expects and must not fail the gate. */
  readonly allowStatuses?: readonly number[];
  /** Resource URL substrings to ignore (analytics beacons, etc.). */
  readonly ignoreUrlIncludes?: readonly string[];
}

export interface PageHealthReport {
  readonly consoleErrors: string[];
  readonly pageErrors: string[];
  readonly failedResponses: string[];
}

/** Attach listeners; call `report()` / `assertClean()` after the flow under test. */
export class PageHealth {
  readonly consoleErrors: string[] = [];
  readonly pageErrors: string[] = [];
  readonly failedResponses: string[] = [];
  private readonly allow: ReadonlySet<number>;
  private readonly ignoreUrlIncludes: readonly string[];

  constructor(page: Page, options: PageHealthOptions = {}) {
    this.allow = new Set(options.allowStatuses ?? []);
    this.ignoreUrlIncludes = options.ignoreUrlIncludes ?? [];
    page.on("console", (message) => {
      if (message.type() === "error") this.consoleErrors.push(message.text());
    });
    page.on("pageerror", (error) => {
      this.pageErrors.push(error.message);
    });
    page.on("response", (response) => this.note(response));
  }

  private note(response: Response): void {
    const status = response.status();
    if (status < 400) return;
    if (this.allow.has(status)) return;
    const url = response.url();
    if (this.ignoreUrlIncludes.some((needle) => url.includes(needle))) return;
    const type = response.request().resourceType();
    if (type !== "xhr" && type !== "fetch") return;
    this.failedResponses.push(`${status} ${response.request().method()} ${url}`);
  }

  report(): PageHealthReport {
    return {
      consoleErrors: [...this.consoleErrors],
      pageErrors: [...this.pageErrors],
      failedResponses: [...this.failedResponses],
    };
  }

  /** Throw a single Error listing everything that failed the gate. */
  assertClean(label = "page health"): void {
    const parts: string[] = [];
    if (this.consoleErrors.length) parts.push(`console.error: ${this.consoleErrors.join(" | ")}`);
    if (this.pageErrors.length) parts.push(`pageerror: ${this.pageErrors.join(" | ")}`);
    if (this.failedResponses.length) parts.push(`xhr/fetch 4xx/5xx: ${this.failedResponses.join(" | ")}`);
    if (parts.length) throw new Error(`${label}: ${parts.join("; ")}`);
  }
}

/**
 * Waits for the page Chrome puts in place of an answer with nothing in it. `goto` fails some 60 ms before that page is
 * there, and a picture taken between the two is refused at times ("Unable to capture screenshot").
 */
export async function chromesOwnPage(page: Page): Promise<void> {
  await page.waitForURL("chrome-error://chromewebdata/", { waitUntil: "load", timeout: 5_000 });
}

/** Start collecting for `page` (same options as the constructor). */
export function watchPage(page: Page, options?: PageHealthOptions): PageHealth {
  return new PageHealth(page, options);
}
