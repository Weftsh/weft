"use client";

// "Remove preview", on the row that shows a preview's address, the line that says which day one goes, and the
// line that says who removed one (decision 0258).
// The button is there with the row. The dialog it opens comes later: its code is fetched when someone is about to press
// it, so a visit that removes nothing never loads it (decision 0042). It stands beside the list, not in the row: the
// button moves to another row when the branch gets a newer deployment, and the dialog has to outlive that. The button
// carries `data-agent-confirm`, as the dialog's own does: a browser agent leaves it to a person.

import type { Deployment } from "@weft/sdk";
import { Button } from "@weft/ui";
import { useState, type ReactNode } from "react";

import { later } from "./later.tsx";
import { removedBy, REMOVES_PREVIEW, removerId } from "./removed.ts";
import { ago, at, dayOf } from "./when.ts";

const Dialog = later(() => import("./remove-preview-dialog.tsx").then((m) => m.RemovePreviewDialog), true);

/** The one dialog that removes a preview of the project `name`, for the page to draw outside its rows, and what opens it
 * for a branch. */
export function useRemovePreview(name: string, onRemoved: () => void) {
  // Nothing is drawn before it is first asked for.
  const [asked, setAsked] = useState<{ readonly branch: string; readonly open: boolean }>();
  const ask = async (branch: string) => {
    await Dialog.there();
    setAsked({ branch, open: true });
  };
  let dialog: ReactNode = null;
  if (asked) {
    const { branch, open } = asked;
    const change = (now: boolean) => setAsked({ branch, open: now });
    // A dialog of its own for each branch, so that none begins with what was said of another.
    dialog = (
      <Dialog key={branch} name={name} branch={branch} open={open} onOpenChange={change} onRemoved={onRemoved} />
    );
  }
  return { ask, dialog };
}

export function RemovePreview({ branch, ask }: { branch: string; ask: (branch: string) => Promise<void> }) {
  return (
    <Button
      id={removerId(branch)}
      variant="ghost"
      size="sm"
      onClick={() => ask(branch)}
      onPointerEnter={Dialog.preload}
      onFocus={Dialog.preload}
      data-agent-confirm={REMOVES_PREVIEW}
      aria-haspopup="dialog"
      aria-label={`Remove preview ${branch}`}
    >
      Remove preview
    </Button>
  );
}

/** The day the preview of a branch deleted on GitHub goes, at `when`. */
export function GoesLine({ when }: { when: number }) {
  return (
    <p className="text-sm text-muted-foreground">
      Goes on <time title={at(when)}>{dayOf(when)}</time>: its branch was deleted on GitHub.
    </p>
  );
}

/** Who removed `deployment` with its branch's preview, and when. */
export function RemovedLine({ deployment }: { deployment: Deployment }) {
  const when = deployment.removed_at;
  return (
    <p className="text-sm text-muted-foreground">
      {removedBy(deployment.removed_by)}
      {when === undefined ? null : (
        <>
          {" · "}
          <time title={at(when)}>{ago(when)}</time>
        </>
      )}
    </p>
  );
}
