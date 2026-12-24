// When the page on the screen was opened. What was asked for before that is not what its parts draw as current
// (`use-operation.ts`). By itself, because `instrumentation-client.ts` is in the first script of every page.

/** Its address loaded, until a link or the browser's back or forward button opens another. */
let opened = 0;

/** A page is being opened. Said before any of it is drawn, so by whoever has it drawn, never by a listener beside it. */
export function pageOpened(): void {
  opened = Date.now();
}

export function pageOpenedAt(): number {
  return opened;
}
