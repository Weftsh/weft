"use client";

// The dialog "Remove preview" opens (`remove-preview.tsx`): the branch is typed before its preview goes, as
// `weft previews remove` takes it away (decision 0258). A refusal is said in it, in the API's words.

import { call } from "@weft/sdk";
import { Confirm } from "@weft/ui";

import { REMOVES_PREVIEW, removerId } from "./removed.ts";

export interface RemovePreviewDialogProps {
  /** The project's name. */
  readonly name: string;
  readonly branch: string;
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly onRemoved: () => void;
}

export function RemovePreviewDialog({ name, branch, open, onOpenChange, onRemoved }: RemovePreviewDialogProps) {
  const remove = async () => {
    await call("previews.remove", { name, branch });
    onRemoved();
  };
  return (
    <Confirm
      verb="Remove preview"
      subject={branch}
      title={`Remove the preview of ${branch}?`}
      consequence={REMOVES_PREVIEW}
      confirmLabel="Remove preview"
      action={remove}
      open={open}
      onOpenChange={onOpenChange}
      focusAfter={() => document.getElementById(removerId(branch))}
    />
  );
}
