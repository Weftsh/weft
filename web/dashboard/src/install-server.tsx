"use client";

// Installing Weft on a server connected over SSH: by the control plane over SSH (`weft servers install`), which
// checks the server first and installs nothing on one that cannot run it; or by a script a person runs there as
// root (`weft servers install-script`), shown only when asked for, since it holds the server's own key.

import { call, type ServerInstalled } from "@weft/sdk";
import { Button, Command, Notice } from "@weft/ui";
import { useState } from "react";

import { asApiError } from "./use-operation.ts";

/** What installing did, in the CLI's words, with what it ran. */
export function Installed({ installed }: { installed: ServerInstalled }) {
  return (
    <div className="grid gap-2">
      <Notice>
        {`Installed Weft on ${installed.id} (${installed.system}, ${installed.arch}). Its agent dials out to the control plane, and the server shows as online here within seconds.`}
      </Notice>
      {(installed.warnings ?? []).map((warning) => (
        <Notice key={warning} tone="error">{`Warning: ${warning}`}</Notice>
      ))}
      <details className="text-sm">
        <summary className="cursor-pointer text-muted-foreground">What it ran</summary>
        <pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-muted px-3 py-2 font-mono text-xs">
          {installed.log}
        </pre>
      </details>
    </div>
  );
}

export function InstallServer({
  id,
  addKey,
  onInstalled,
}: {
  id: string;
  addKey: string;
  onInstalled: (installed: ServerInstalled) => void;
}) {
  // Kept apart, so asking for the script after an install was refused still shows why it was.
  const [refused, setRefused] = useState<string>();
  const [scriptError, setScriptError] = useState<string>();
  const [script, setScript] = useState<string>();

  async function install() {
    setRefused(undefined);
    try {
      onInstalled(await call("servers.install", { id }));
    } catch (thrown) {
      setRefused(asApiError(thrown).message);
    }
  }

  async function showScript() {
    setScriptError(undefined);
    try {
      setScript((await call("servers.install_script", { id })).script.trimEnd());
    } catch (thrown) {
      setScriptError(asApiError(thrown).message);
    }
  }

  return (
    <div className="grid gap-3 rounded-md border border-dashed border-border p-3">
      <Command caption="Weft is not installed here yet. First add Weft's key to the server:" text={addKey} />
      <div className="flex flex-wrap gap-2">
        {/* An install takes several seconds: the button says it is under way rather than looking pressed. */}
        <Button
          variant="primary"
          onClick={install}
          aria-label={`Install over SSH on ${id}`}
          pendingAnnouncement={`Installing Weft on ${id}…`}
        >
          {(state) => (state.pending ? "Installing…" : "Install over SSH")}
        </Button>
        {script ? null : (
          <Button onClick={showScript} aria-label={`Show the install script for ${id}`}>
            Show the install script
          </Button>
        )}
      </div>
      {/* The API's reasons can run to several lines: a list of what the server lacks, or the script's output. */}
      {[refused, scriptError].map((error) =>
        error ? (
          <div key={error} className="whitespace-pre-line">
            <Notice tone="error">{error}</Notice>
          </div>
        ) : null,
      )}
      {script ? (
        <Command
          caption="Or run this on the server as root. It holds the server's own key: run it there and nowhere else."
          text={script}
        />
      ) : null}
    </div>
  );
}
