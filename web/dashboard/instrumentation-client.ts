// What Next runs before the page's own code. Its router says here that it opens another page before it draws any of it:
// by the browser's back and forward buttons as well as by a link. A listener of our own for the browser's `popstate`
// comes too late: Next's is added first, and React draws the tab, which reads, before the next listener is called.

import { pageOpened } from "./src/page-opened.ts";

export function onRouterTransitionStart(): void {
  pageOpened();
}
