"use client";

// Hands the page's controls to an AI agent in the browser, in a browser that offers WebMCP; does nothing, and
// loads nothing, in one that does not (decision 0042). Rendered once per page, by `Shell` (in the root layout it
// would make Next ship the layout's router as a chunk of its own: a kilobyte more on every page).

import { bridgeToBrowserAgent } from "@weft/ui";
import { useEffect } from "react";

export function AgentBridge() {
  useEffect(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    bridgeToBrowserAgent().then(
      (stopping) => (gone ? stopping?.() : (stop = stopping)),
      // The page works as it is for the person; only the agent goes without its tools, so say why where a
      // developer looks.
      (error: unknown) => console.warn("The browser's agent could not be given this page's tools:", error),
    );
    return () => {
      gone = true;
      stop?.();
    };
  }, []);
  return null;
}
