// What an AI agent in the browser may do with the dashboard, and the tools that let it: the UI SDK's bridge, loaded where
// a browser has a use for it (`agent.ts`).

import { createAgent, registerTools } from "@ui-sdk/react/agent";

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

/** Registers the agent's tools; what stops them. */
export function register() {
  const agent = createAgent({ allow: allowStep });
  return registerTools(agent, { allow: allowStep });
}
