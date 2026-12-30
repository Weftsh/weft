"use client";

// What every page of the demo says: that it is sample data, and the way to one's own. In the header's row, where a login
// stands; on a narrow screen a bar along the bottom edge, which the page ends above (`session.tsx`, `globals.css`). It
// wraps where a login is cut off, and its room at the sides is for the button's focus, which that would cut too. It
// goes to the dashboard after GitHub, never back here: this project is not in the person's team.

import { signInUrl } from "@weft/sdk";
import { buttonClass } from "@weft/ui";

export function DemoBar() {
  return (
    <div className="flex items-center gap-3 whitespace-normal max-lg:fixed max-lg:inset-x-0 max-lg:bottom-0 max-lg:z-10 max-lg:justify-between max-lg:border-t max-lg:border-border max-lg:bg-card max-lg:px-4 max-lg:pt-1.5 lg:p-1 max-lg:pb-[calc(0.375rem+env(safe-area-inset-bottom))]">
      <p className="text-sm text-muted-foreground">This is sample data</p>
      <a href={signInUrl("/", "demo")} className={`${buttonClass("primary", "sm")} max-lg:h-10 max-lg:px-4`}>
        Continue with GitHub
      </a>
    </div>
  );
}
