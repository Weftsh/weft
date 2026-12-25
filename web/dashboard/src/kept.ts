// Joins the browser's own storage, lock, clock and mark to what draws an answer kept from an earlier visit
// (kept-draw.ts) and to what keeps, trims and removes them (kept-write.ts): decision 0263. `use-operation.ts` alone
// asks it.

import type { SessionOperationId } from "@weft/sdk";

import { browserStorage } from "./browser-storage.ts";
import { type Browser, drawKept, ENTRY } from "./kept-draw.ts";
import type { KeptId } from "./kept-list.ts";
import type { Came } from "./kept-write.ts";
import { markNow } from "./mark.ts";

const browser: Browser = {
  storage: browserStorage(),
  locks: typeof navigator === "undefined" ? undefined : navigator.locks,
  now: Date.now,
  mark: markNow,
  // A digest of the files that say the answers' shape, made as the dashboard is built (`next.config.mjs`).
  shape: process.env.WEFT_SHAPE ?? "",
};

/** The answer kept for a read, for a tab told that it acts for `told`. Without the fields `kept-list.ts` leaves out. */
export function drawnFromBefore(id: SessionOperationId, inputs: unknown, told?: string | null) {
  return drawKept(id as KeptId, inputs as never, browser, told);
}

let writer: Promise<typeof import("./kept-write.ts") | undefined> | undefined;

/** What writes, loaded once a page is drawn: the first to ask for it is an effect. */
function writing() {
  writer ??= import("./kept-write.ts").catch(() => {
    // Nothing is kept then, nor what was there: nobody would remove it when its team or its sign-in ends.
    try {
      browser.storage?.removeItem(ENTRY);
    } catch {
      // Refused, as it was to whoever would draw it.
    }
    return undefined;
  });
  return writer;
}

/** Removes what is kept under another sign-in than this browser's, or once it has none. */
export function sweep(): void {
  void writing().then((write) => write?.sweepKept(browser));
}

export function keep(came: Came): void {
  void writing().then((write) => write?.keepAnswer(came, browser));
}
