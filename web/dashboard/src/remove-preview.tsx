"use client";

// "Remove preview", on the row that shows a preview's address, and the line that says who removed one (decision 0258).
// The button is there with the row. The dialog it opens comes later: its code is fetched when someone is about to press
// it, so a visit that removes nothing never loads it (decision 0042). It carries `data-agent-confirm`, as the dialog's
// own button does: a browser agent leaves it to a person.

import type { Deployment } from "@weft/sdk";
import { Button } from "@weft/ui";
import { useState } from "react";

import { later } from "./later.tsx";
import { removedBy, REMOVES_PREVIEW } from "./removed.ts";
import { ago, at } from "./when.ts";

const Dialog = later(() => import("./remove-preview-dialog.tsx").then((m) => m.RemovePreviewDialog), true);

interface Props {
  /** The project's name. */
  readonly name: string;
  readonly branch: string;
  readonly onRemoved: () => void;
}

export function RemovePreview({ name, branch, onRemoved }: Props) {
  // Not drawn before it is first asked for.
  const [open, setOpen] = useState<boolean>();
  const ask = async () => {
    await Dialog.there();
    setOpen(true);
  };
  return (
    <>
      <Button
        variant="ghost"
        size="sm"
        onClick={ask}
        onPointerEnter={Dialog.preload}
        onFocus={Dialog.preload}
        data-agent-confirm={REMOVES_PREVIEW}
        aria-haspopup="dialog"
        aria-label={`Remove preview ${branch}`}
      >
        Remove preview
      </Button>
      {open === undefined ? null : (
        <Dialog name={name} branch={branch} open={open} onOpenChange={setOpen} onRemoved={onRemoved} />
      )}
    </>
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
