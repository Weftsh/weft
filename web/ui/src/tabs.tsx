// A page's tabs as links (decision 0042, rules for browser agents): which tab is open lives in the URL, so it can
// be bookmarked, shared and reloaded, and the open one says so to assistive technology with `aria-current`.

import { cx } from "./cx.ts";

export interface TabLink {
  readonly id: string;
  readonly label: string;
  readonly href: string;
}

export function TabLinks({ label, tabs, current }: { label: string; tabs: readonly TabLink[]; current: string }) {
  return (
    <nav aria-label={label} className="-mx-4 overflow-x-auto px-4">
      <ul className="flex min-w-max gap-1 border-b border-border">
        {tabs.map((tab) => {
          const open = tab.id === current;
          return (
            <li key={tab.id}>
              <a
                href={tab.href}
                aria-current={open ? "page" : undefined}
                className={cx(
                  "-mb-px inline-flex h-10 items-center border-b-2 px-3 text-sm font-medium",
                  "focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-ring",
                  open ? "border-accent text-foreground" : "border-transparent text-muted-foreground hover:text-foreground",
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
