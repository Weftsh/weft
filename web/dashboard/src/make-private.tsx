"use client";

// The button that makes a project private or public again, as `weft access private` does (decision 0167); the Access
// tab's row says how it stands. Either way changes at once who reaches the app, so the button carries
// `data-agent-confirm`: a browser agent leaves it to a person. The control plane refuses a project with custom
// domains, and its words are shown.

import { call } from "@weft/sdk";
import { Button, Notice } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./use-operation.ts";

export function MakePrivate({
  name,
  isPrivate,
  onChanged,
}: {
  name: string;
  isPrivate: boolean;
  onChanged: () => void;
}) {
  const [error, setError] = useState<string>();
  const consequence = isPrivate
    ? `Gives ${name} its public address again: its names go back into DNS, and visitors reach it as its other settings let them.`
    : `Takes ${name}'s public address away at once: its names leave DNS, every visitor is answered 404, and only the projects in its networks reach it, at http://${name}.internal.`;
  async function change() {
    setError(undefined);
    try {
      await call("access.private", { name, private: isPrivate ? "off" : "on" });
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    }
  }
  return (
    <>
      <Button size="sm" onClick={change} data-agent-confirm={consequence} title={consequence}>
        {isPrivate ? "Make public" : "Make private"}
      </Button>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </>
  );
}
