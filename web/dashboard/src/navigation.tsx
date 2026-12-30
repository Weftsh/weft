"use client";

// Moves between the dashboard's pages without loading the page again: a click on a link to one of its pages goes to
// Next's router, and pointing at or focusing one starts that page's reads. Once the browser is idle, the code of
// every page and of this page's tabs is fetched, so a page opened for the first time waits only for its answers. Links stay plain
// `<a href>`s (`next/link` would add to every page's JavaScript), so a link opened in a new tab or a window, a
// download, or a link anywhere else is the browser's as ever (decision 0042, "Fast by construction").

import { useRouter } from "next/navigation";
import { useEffect } from "react";

import { inDemo, leftOut } from "./demo.ts";
import { isDashboardPage } from "./links.ts";
import { pageOpened } from "./page-opened.ts";
import { preloadFor } from "./preload.ts";

/** Runs `then` once the browser has nothing else to do (soon after, where it cannot say); returns a way to cancel. */
function whenIdle(then: () => void): () => void {
  if (typeof window.requestIdleCallback === "function") {
    const asked = window.requestIdleCallback(then, { timeout: 2000 });
    return () => window.cancelIdleCallback(asked);
  }
  const asked = window.setTimeout(then, 200);
  return () => window.clearTimeout(asked);
}

/** The dashboard page a link leads to, if it is one of its own and opens in this tab. */
function pageOf(target: EventTarget | null): URL | undefined {
  // An `<a>` inside an SVG is no link of the page's: its `href` is not an address.
  const link = target instanceof Element ? target.closest("a") : null;
  if (!(link instanceof HTMLAnchorElement) || !link.href) return undefined;
  if (link.hasAttribute("download") || (link.target && link.target !== "_self")) return undefined;
  const url = new URL(link.href);
  return url.origin === window.location.origin && isDashboardPage(url.pathname) ? url : undefined;
}

/** Starts the reads of the page at `url`, but of one the demo has no samples of: it would refuse them. */
function startReads(url: URL): void {
  if (!inDemo() || !leftOut(url.pathname)) preloadFor(url);
}

export function Navigation() {
  const router = useRouter();
  useEffect(() => {
    // This page's own reads go out beside the sign-in check, not after it.
    const here = new URL(window.location.href);
    startReads(here);
    const cancel = whenIdle(() => {
      // One that cannot be fetched is no loss: what it would have brought comes when it is opened.
      import("./ahead.ts").then(
        ({ fetchAhead }) => fetchAhead((page) => router.prefetch(page), here),
        () => undefined,
      );
    });
    const prefetch = (event: Event) => {
      const url = pageOf(event.target);
      if (!url) return;
      startReads(url);
      router.prefetch(url.pathname + url.search);
    };
    const click = (event: MouseEvent) => {
      const own = !event.defaultPrevented && event.button === 0;
      if (!own || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      const url = pageOf(event.target);
      if (!url) return;
      event.preventDefault();
      const to = url.pathname + url.search + url.hash;
      if (url.href === window.location.href) return;
      // Another tab of the same page changes only the query: Next's router follows the browser's own history, so
      // nothing is fetched to draw it. Another page goes through the router, which has its code by now, and which says
      // itself that it opens one, as it does for the back and forward buttons (`instrumentation-client.ts`).
      if (url.pathname === window.location.pathname) {
        pageOpened();
        window.history.pushState(null, "", to);
      } else router.push(to);
    };
    document.addEventListener("pointerover", prefetch);
    document.addEventListener("focusin", prefetch);
    document.addEventListener("click", click);
    return () => {
      cancel();
      document.removeEventListener("pointerover", prefetch);
      document.removeEventListener("focusin", prefetch);
      document.removeEventListener("click", click);
    };
  }, [router]);
  return null;
}
