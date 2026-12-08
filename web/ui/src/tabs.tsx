"use client";

// A page's tabs as links (decision 0042, rules for browser agents): which tab is open lives in the URL, so it can
// be bookmarked, shared and reloaded, and the open one says so to assistive technology with `aria-current`. On a
// narrow screen the row scrolls sideways, the open tab is scrolled into it, so it never starts out of sight, and the
// row fades out at the edge while more tabs wait beyond it, so a cut-off tab reads as "scroll for more". The wrapper
// is `min-w-0` so a grid it sits in never widens to the whole row (that was the page scrolling sideways).

import { useEffect, useRef, useState } from "react";

import { cx } from "./cx.ts";

export interface TabLink {
  readonly id: string;
  readonly label: string;
  readonly href: string;
}

export function TabLinks({ label, tabs, current }: { label: string; tabs: readonly TabLink[]; current: string }) {
  const open = useRef<HTMLAnchorElement>(null);
  const row = useRef<HTMLElement>(null);
  const [more, setMore] = useState(false);
  useEffect(() => {
    // Within the row only: `nearest` leaves the page where it is when the tab is already in sight.
    open.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [current]);
  useEffect(() => {
    const nav = row.current;
    if (!nav) return;
    const check = () => setMore(nav.scrollLeft + nav.clientWidth < nav.scrollWidth - 1);
    check();
    nav.addEventListener("scroll", check, { passive: true });
    const resized = new ResizeObserver(check);
    resized.observe(nav);
    return () => {
      nav.removeEventListener("scroll", check);
      resized.disconnect();
    };
  }, []);
  return (
    <div className="relative -mx-4 min-w-0">
      <nav ref={row} aria-label={label} className="scroll-px-4 overflow-x-auto px-4">
        <ul className="flex min-w-max gap-1 border-b border-border">
          {tabs.map((tab) => {
            const isOpen = tab.id === current;
            return (
              <li key={tab.id}>
                <a
                  ref={isOpen ? open : undefined}
                  href={tab.href}
                  aria-current={isOpen ? "page" : undefined}
                  className={cx(
                    "-mb-px inline-flex h-10 items-center border-b-2 px-3 text-sm font-medium",
                    "focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-ring",
                    isOpen
                      ? "border-accent text-foreground"
                      : "border-transparent text-muted-foreground hover:text-foreground",
                  )}
                >
                  {tab.label}
                </a>
              </li>
            );
          })}
        </ul>
      </nav>
      {more ? (
        <span
          aria-hidden="true"
          className="pointer-events-none absolute inset-y-0 right-0 w-12 bg-linear-to-l from-background"
        />
      ) : null}
    </div>
  );
}
