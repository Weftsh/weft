"use client";

// A page's tabs as links (decision 0042, rules for browser agents): which tab is open lives in the URL, so it can
// be bookmarked, shared and reloaded, and the open one says so to assistive technology with `aria-current`. On a
// narrow screen the row scrolls sideways, and the open tab is scrolled into it, so it never starts out of sight.

import { useEffect, useRef } from "react";

import { cx } from "./cx.ts";

export interface TabLink {
  readonly id: string;
  readonly label: string;
  readonly href: string;
}

export function TabLinks({ label, tabs, current }: { label: string; tabs: readonly TabLink[]; current: string }) {
  const open = useRef<HTMLAnchorElement>(null);
  useEffect(() => {
    // Within the row only: `nearest` leaves the page where it is when the tab is already in sight.
    open.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [current]);
  return (
    <nav aria-label={label} className="-mx-4 scroll-px-4 overflow-x-auto px-4">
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
                  isOpen ? "border-accent text-foreground" : "border-transparent text-muted-foreground hover:text-foreground",
                )}
              >
                {tab.label}
              </a>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
