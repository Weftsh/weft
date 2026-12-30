// The dashboard for an AI agent in the browser (decision 0042, "WebMCP: yes"). In a browser that offers WebMCP
// (`document.modelContext`), the UI SDK's agent bridge is loaded and its three tools registered: `snapshot` reads
// the page, `query` finds what is on it, `act` does a task in one call through the same controls a person uses.
// A browser without it loads none of the bridge's code. The bridge hears controls made before it loads, so it
// can come after the page's first render.

/** A browser's WebMCP, as far as the dashboard needs to know it is there. */
interface WithModelContext {
  readonly modelContext?: unknown;
}

/** Registers the agent's tools if this browser offers WebMCP; what stops them, or nothing when it does not. */
export async function bridgeToBrowserAgent(): Promise<(() => void) | undefined> {
  if (typeof document === "undefined" || !(document as WithModelContext).modelContext) return undefined;
  return (await import("./agent-tools.ts")).register();
}
