// The dashboard for an AI agent in the browser (decision 0042, "WebMCP: yes"). In a browser that offers WebMCP
// (`document.modelContext`), the UI SDK's agent bridge is loaded and its three tools registered: `snapshot` reads
// the page, `query` finds what is on it, `act` does a task in one call through the same controls a person uses.
// A browser without it loads none of the bridge's code. The bridge hears controls made before it loads, so it
// can come after the page's first render.

/** A browser's WebMCP, as far as the dashboard needs to know it is there. */
interface WithModelContext {
  readonly modelContext?: unknown;
}

/**
 * Why a step on a control marked `data-agent-confirm` does not run. What the agent reads on the page may be anyone's
 * words, so giving access, choosing the code that runs, spending the team's money, removing something or changing
 * production is a person's to do, and the agent is told so in the words the UI SDK uses for it.
 */
export function needsAPerson(confirm: string): Error {
  const what = confirm.replace(/\.$/, "");
  return new Error(`Needs a person: "${what}". Ask them to do it themselves, on the page; there is no other way.`);
}

/** Lets every step run but one that changes what a person must: those are refused, never asked about. */
export function allowStep(step: { readonly confirm?: string }): true {
  if (step.confirm) throw needsAPerson(step.confirm);
  return true;
}

/** Registers the agent's tools if this browser offers WebMCP; what stops them, or nothing when it does not. */
export async function bridgeToBrowserAgent(): Promise<(() => void) | undefined> {
  if (typeof document === "undefined" || !(document as WithModelContext).modelContext) return undefined;
  const { createAgent, registerTools } = await import("@ui-sdk/react/agent");
  const agent = createAgent({ allow: allowStep });
  return registerTools(agent, { allow: allowStep });
}
