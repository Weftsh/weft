"use client";

// Installing Weft on a server connected over SSH: by the control plane over SSH (`weft servers install`), which
// checks the server first and installs nothing on one that cannot run it; or by a command a person runs where they ran
// `weft login`, shown only when asked for, which sends the install script over their own SSH. The page is never given the
// script: it holds the server's own key, and a browser's session is given none (`weft_contracts::secrets`). A server
// that lets its user in by password is installed with a one-time password in place of adding the key by hand
// (decision 0070): the field is emptied the moment it is sent, and nothing here keeps it.

import { call, type ServerInstalled } from "@weft/sdk";
import { Button, Command, Notice, TextField, Words } from "@weft/ui";
import { useState, type FormEvent } from "react";

import { install, useInstall } from "./installs.ts";
import { keyAfterInstall } from "./server-words.ts";

/** What installing did, in the CLI's words, with what it ran. */
export function Installed({ installed }: { installed: ServerInstalled }) {
  const key = keyAfterInstall(installed);
  return (
    <div className="grid gap-2">
      <Notice>
        {`Installed Weft on ${installed.id} (${installed.system}, ${installed.arch}). Its agent dials out to the control plane, and the server shows as online here within seconds.`}
      </Notice>
      {key ? (
        <p className="text-sm text-muted-foreground">
          <Words text={key} />
        </p>
      ) : null}
      {(installed.warnings ?? []).map((warning) => (
        <Notice key={warning} tone="error">{`Warning: ${warning}`}</Notice>
      ))}
      <details className="text-sm">
        <summary className="cursor-pointer py-0.5 text-muted-foreground">What it ran</summary>
        <pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap break-all rounded-md border border-border bg-muted px-3 py-2 font-mono text-xs">
          {installed.log}
        </pre>
      </details>
    </div>
  );
}

export function InstallServer({
  id,
  user,
  addKey,
  installCommand,
  onInstalled,
}: {
  id: string;
  /** Who Weft signs in as, to name whose password it asks for. */
  user?: string | undefined;
  addKey: string;
  /** The command that installs Weft over the person's own SSH, as the API gives it. */
  installCommand?: string | undefined;
  onInstalled: () => void;
}) {
  const known = useInstall(id);
  const [byHand, setByHand] = useState(false);
  // Back on the page, the form it was sent from is open again: its button says how that goes.
  const [withPassword, setWithPassword] = useState(known?.way === "password");
  // One at a time, whichever button began it: neither can be pressed until it ends.
  const running = known?.state === "running" ? known.way : undefined;

  async function installWith(password?: string) {
    const send = () => call("servers.install", password ? { id, password } : { id });
    if (await install(id, password ? "password" : "key", send)) onInstalled();
  }

  async function installWithPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    // Enter in the field asks too: what was typed stays until it can be sent.
    if (running) return;
    const form = event.currentTarget;
    const password = String(new FormData(form).get("password") ?? "");
    form.reset();
    await installWith(password);
  }

  return (
    <div className="grid gap-3 rounded-md border border-dashed border-border p-3">
      <Command
        caption="Weft is not installed here yet. First add Weft's key to the server:"
        text={addKey}
        what={`the command that adds Weft's key to ${id}`}
      />
      <div className="flex flex-wrap gap-2">
        {/* An install takes several seconds: the button says it is under way rather than looking pressed. */}
        <Button
          variant="primary"
          onClick={() => installWith()}
          disabled={running !== undefined}
          focusableWhenDisabled
          data-agent-confirm={`Runs Weft's install as root on ${id}.`}
          aria-label={running === "key" ? `Installing… on ${id}` : `Install over SSH on ${id}`}
          pendingAnnouncement={`Installing Weft on ${id}…`}
        >
          {running === "key" ? "Installing…" : "Install over SSH"}
        </Button>
        {installCommand && !byHand ? (
          <Button onClick={() => setByHand(true)} aria-label={`Show the install command for ${id}`}>
            Show the install command
          </Button>
        ) : null}
        <Button
          variant="link"
          aria-expanded={withPassword}
          onClick={() => setWithPassword(!withPassword)}
          aria-label={withPassword ? `Add the key instead to ${id}` : `Use a password instead for ${id}`}
        >
          {withPassword ? "Add the key instead" : "Use a password instead"}
        </Button>
      </div>
      {withPassword ? (
        <form
          onSubmit={installWithPassword}
          aria-label={`Install on ${id} with a password`}
          className="grid gap-3 sm:grid-cols-[1fr_auto] sm:items-start"
        >
          <TextField
            name="password"
            label={user ? `${user}'s password on the server` : "The password on the server"}
            description="Weft signs in with it once, to add its key, and keeps it nowhere."
            required
            secret
            hint="Say the password, or add the key instead."
          />
          <Button
            type="submit"
            disabled={running !== undefined}
            focusableWhenDisabled
            className="sm:mt-6"
            data-agent-confirm={`Runs Weft's install as root on ${id}.`}
          >
            {running === "password" ? "Installing…" : "Install with the password"}
          </Button>
        </form>
      ) : null}
      {/* The API's reasons can run to several lines: a list of what the server lacks, or the script's output. */}
      {known?.state === "refused" ? (
        <div className="whitespace-pre-line">
          <Notice tone="error">{known.why}</Notice>
        </div>
      ) : null}
      {installCommand && byHand ? (
        <Command
          caption="Or run this where you ran `weft login`. It installs Weft over your own SSH."
          text={installCommand}
          what={`the command that installs Weft on ${id}`}
        />
      ) : null}
    </div>
  );
}
