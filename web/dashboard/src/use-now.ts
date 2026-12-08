"use client";

// The time as a page draws it: read as the page opens and again every so often, so what it says ("14:05", the last bar
// of a chart) moves on while it stays open. Drawing never reads the clock itself: React may draw a component again at
// any moment and expects the same answer each time (the React Compiler's rule, held by ESLint, decision 0128).

import { useEffect, useState } from "react";

export function useNow(everyMs: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const every = setInterval(() => setNow(Date.now()), everyMs);
    return () => clearInterval(every);
  }, [everyMs]);
  return now;
}
