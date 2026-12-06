// A refusal from the API, as a notice. One that waits for the team's plan (decision 0087) ends, for the CLI, with
// `(weft billing checkout)`; here it links to the Plan tab instead.

import { Notice } from "@weft/ui";

import { teamHref } from "./links.ts";
import { waitsForPlan, withoutCommand } from "./plan-words.ts";

export function Refused({ text }: { text: string }) {
  return (
    <Notice tone="error">
      {withoutCommand(text)}
      {waitsForPlan(text) ? (
        <>
          {". "}
          <a href={teamHref("plan")} className="font-medium underline underline-offset-4">
            Add a card
          </a>
        </>
      ) : null}
    </Notice>
  );
}
