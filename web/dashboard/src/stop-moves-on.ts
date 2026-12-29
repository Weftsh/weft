// Read by the list of projects and by a project's own page, so in a file of its own: the page then loads none of the
// words of the list's rows (`standing.ts`).

import type { Project } from "@weft/sdk";

/** Whether a stopped project is about to say something else by itself: that every server has ended it, or that the
 * deploy that is to start it went live, or did not. */
export function stopMovesOn({ stopped }: Project): boolean {
  return stopped?.state === "stopping" || stopped?.starts_with !== undefined;
}
