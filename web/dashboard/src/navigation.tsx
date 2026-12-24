"use client";

// Moves between the dashboard's pages without loading the page again: a click on a link to one of its pages goes to
// Next's router, and pointing at or focusing one starts that page's reads. Once the browser is idle, the code of
// every page and of this page's tabs is fetched, so a page opened for the first time waits only for its answers. Links stay plain
// `<a href>`s (`next/link` would add to every page's JavaScript), so a link opened in a new tab or a window, a
// download, or a link anywhere else is the browser's as ever (decision 0042, "Fast by construction").

import { useRouter } from "next/navigation";
import { useEffect } from "react";

import { isDashboardPage, MARKETPLACE_HREF, NETWORKS_HREF, SERVERS_HREF, teamHref } from "./links.ts";
import { preloadFor, tabsOf } from "./preload.ts";
import { pageOpened } from "./use-operation.ts";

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

export function Navigation() {
  const router = useRouter();
  useEffect(() => {
    // This page's own reads go out beside the sign-in check, not after it.
    const here = new URL(window.location.href);
    preloadFor(here);
    const cancel = whenIdle(() => {
      for (const page of ["/", "/project/", SERVERS_HREF, NETWORKS_HREF, MARKETPLACE_HREF, teamHref()]) {
        router.prefetch(page);
      }
      tabsOf(here);
    });
    const prefetch = (event: Event) => {
      const url = pageOf(event.target);
      if (!url) return;
      preloadFor(url);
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
      pageOpened();
      // Another tab of the same page changes only the query: Next's router follows the browser's own history, so
      // nothing is fetched to draw it. Another page goes through the router, which has its code by now.
      if (url.pathname === window.location.pathname) window.history.pushState(null, "", to);
      else router.push(to);
    };
    document.addEventListener("pointerover", prefetch);
    document.addEventListener("focusin", prefetch);
    document.addEventListener("click", click);
    // The browser's back and forward buttons. Before Next's own listener, which draws the page.
    window.addEventListener("popstate", pageOpened, { capture: true });
    return () => {
      cancel();
      document.removeEventListener("pointerover", prefetch);
      document.removeEventListener("focusin", prefetch);
      document.removeEventListener("click", click);
      window.removeEventListener("popstate", pageOpened, { capture: true });
    };
  }, [router]);
  return null;
}
