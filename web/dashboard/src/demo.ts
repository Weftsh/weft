// Whether this browser looks around the demo (decision 2439), and what the demo has no samples of. Every page loads this,
// so it is small: what somebody in the demo sees comes apart (`demo-parts.tsx`).

import { markNow } from "./mark.ts";

/** A page, or a tab of a project's, that the demo says the purpose of and has no samples for. */
export type LeftOut = "Marketplace" | "Networks" | "Team" | "variables" | "domains" | "access" | "settings";

/** Whether the mark of this browser's sign-in is the demo's: known before anything has answered, so that a page asks for
 * nothing the demo would refuse. */
export const inDemo = (): boolean => /^demo_/.test(markNow() ?? "");

/** Whether a page, by its name or its path, or a tab of a project's is left out. */
export const leftOut = (what: string): what is LeftOut =>
  /^\/?(marketplace|networks|team|variables|domains|access|settings)\b/i.test(what);
