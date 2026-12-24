"use client";

// Diagnose a server, as `weft servers diagnose` does (decision 0081): what Weft knows of it (its agent's health, the
// apps on it, where the team's builds are kept and the recent activity that names it) saved as a file named for the
// server and the day, for the person to send to support. Nothing in it is secret, and Weft sends it nowhere itself.

import { call } from "@weft/sdk";
import { Button, Notice } from "@weft/ui";
import { useState } from "react";

import { diagnosed, diagnosisFile } from "./server-words.ts";
import { asApiError } from "./use-operation.ts";

type Said = { readonly tone: "note" | "error"; readonly text: string };

export function DiagnoseServer({ id }: { id: string }) {
  const [said, setSaid] = useState<Said>();
  const [pending, setPending] = useState(false);
  const diagnose = async () => {
    setSaid(undefined);
    setPending(true);
    try {
      const diagnosis = await call("servers.diagnose", { id });
      const file = diagnosisFile(id, diagnosis.made_at);
      save(file, `${JSON.stringify(diagnosis, null, 2)}\n`);
      setSaid({ tone: "note", text: diagnosed(file) });
    } catch (thrown) {
      setSaid({ tone: "error", text: asApiError(thrown).message });
    } finally {
      setPending(false);
    }
  };
  // Drawn in the row's actions beside Drain; `contents` keeps the notice a flex child of the row so it spans the full
  // width under Diagnose, Drain and Destroy. What it says goes on a line of its own under them.
  return (
    <div className="contents">
      <Button
        variant="ghost"
        size="sm"
        onClick={diagnose}
        aria-label={pending ? `Diagnosing… ${id}` : `Diagnose ${id}`}
      >
        {pending ? "Diagnosing…" : "Diagnose"}
      </Button>
      {said ? (
        <div className="order-last basis-full">
          <Notice tone={said.tone}>{said.text}</Notice>
        </div>
      ) : null}
    </div>
  );
}

/** Hands `text` to the browser to save as `file`. */
function save(file: string, text: string) {
  const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = file;
  link.click();
  // The browser has read the blob once the save starts; letting it go a little later leaves it time to.
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
