// Whether what a part of the page draws is an answer this page was given itself, or still one kept from an earlier
// visit (decision 0263). A form that saves what it holds starts only from the first: one filled from a kept answer
// would write back, as it is saved, what somebody changed since.

import { createContext, use, type ReactNode } from "react";

/** Set to the `current` of the read that the forms below start from. */
export const Current = createContext(true);

export function WhenCurrent({ children }: { children: ReactNode }) {
  if (use(Current)) return children;
  return (
    <p aria-busy="true" className="text-sm text-muted-foreground">
      Asking how it is set now…
    </p>
  );
}
