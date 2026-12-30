"use client";

// A change made from a part of a page that shows the thing changed, as a marketplace service's card is.

import { Notice } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./api-error.ts";

/** Runs a change, then has the page read the services again: what it did, in the words `work` gives, or why not. */
export function useChange(onChanged: () => void) {
  const [error, setError] = useState<string>();
  const [done, setDone] = useState<string>();
  const [pending, setPending] = useState(false);
  async function change(work: () => Promise<string | undefined>) {
    setError(undefined);
    setDone(undefined);
    setPending(true);
    try {
      setDone(await work());
      onChanged();
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }
  const said = (
    <>
      {error ? <Notice tone="error">{error}</Notice> : null}
      {done ? <Notice>{done}</Notice> : null}
    </>
  );
  return { said, pending, change };
}
