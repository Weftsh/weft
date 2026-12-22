import assert from "node:assert/strict";
import { test } from "node:test";

import { dressed, own } from "./cx.ts";

// `pnpm typecheck` runs over this file: an `@ts-expect-error` that finds no error is one itself.

test("what a control wears is written own:, and the page's classes are left as they are", () => {
  const control = own("own:h-10 own:px-4", own("own:hover:bg-muted"));
  assert.equal(control, "own:h-10 own:px-4 own:hover:bg-muted");
  assert.equal(dressed(control, "h-auto px-0"), "own:h-10 own:px-4 own:hover:bg-muted h-auto px-0");
  assert.equal(dressed(control), control);
});

test("a control's class without own: is refused, as Button's were when they centred the repository picker", () => {
  // The text Button had in pull requests 43 and 53.
  // @ts-expect-error each of these beat, or lost to, the page's by the stylesheet's order
  own("inline-flex shrink-0 items-center justify-center gap-2 whitespace-nowrap rounded-md font-medium");
  // @ts-expect-error one bare class among marked ones
  own("own:h-10 px-4 own:text-sm");
  // @ts-expect-error a state's variant goes after own:
  own("hover:own:bg-muted");
  // @ts-expect-error a class made at run time, which Tailwind would not find either
  own("own:h-10", String("h-10"));
  // @ts-expect-error nor may one be joined to the page's
  dressed("h-10 px-4", "h-auto");
});
