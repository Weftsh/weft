"use client";

// Connect the team's own bucket, as `weft storage connect` does: where it is, the prefix Weft keeps its objects
// under, and an access key. The control plane writes, reads and deletes a test object before it keeps anything, and
// a refusal names the permission the key lacks. The secret is sealed and never shown again; a browser agent is not
// let read it back (`data-agent-secret`). Beside the form, the least-privilege policy for the key, written by the
// API for the bucket and prefix as they are typed (`storage.policy`).

import { call, type StoragePolicy } from "@weft/sdk";
import { Button, Command, Notice, TextField } from "@weft/ui";
import { useEffect, useState, type FormEvent } from "react";

import { connected } from "./storage-words.ts";
import { Advanced } from "./advanced.tsx";
import { asApiError } from "./use-operation.ts";

/** How long the typing settles before the policy is asked for again. */
const SETTLE_MS = 250;

export function Policy({ bucket, prefix }: { bucket: string; prefix: string }) {
  const [open, setOpen] = useState(false);
  const [policy, setPolicy] = useState<StoragePolicy>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    if (!open || !bucket) return undefined;
    let current = true;
    const timer = setTimeout(() => {
      call("storage.policy", { bucket, prefix })
        .then((answer) => current && (setPolicy(answer), setError(undefined)))
        .catch((thrown: unknown) => current && (setPolicy(undefined), setError(asApiError(thrown).message)));
    }, SETTLE_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [open, bucket, prefix]);
  return (
    <details className="grid gap-3 text-sm" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="cursor-pointer py-0.5 font-medium">The policy the key needs</summary>
      <div className="mt-3 grid gap-3">
        {!bucket ? (
          <p className="text-muted-foreground">Type the bucket&apos;s name, and its policy shows here.</p>
        ) : null}
        {bucket && error ? <Notice tone="error">{error}</Notice> : null}
        {bucket && policy ? (
          <>
            <Command
              caption="On AWS S3 or MinIO, attach this to the key: it may write, read, delete and list under the prefix, and nothing else."
              text={policy.iam}
              what="the policy for AWS S3 or MinIO"
            />
            <ul aria-label="Elsewhere" className="grid gap-1 text-xs text-muted-foreground">
              {policy.elsewhere.map((line) => (
                <li key={line}>{line}</li>
              ))}
            </ul>
          </>
        ) : null}
      </div>
    </details>
  );
}

export function ConnectStorage({ onConnected }: { onConnected: (said?: string) => void }) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  const [typed, setTyped] = useState({ bucket: "", prefix: "weft" });

  function read(form: HTMLFormElement) {
    const data = new FormData(form);
    return (key: string) => String(data.get(key) ?? "").trim();
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const text = read(form);
    setError(undefined);
    setPending(true);
    try {
      const status = await call("storage.connect", {
        endpoint: text("endpoint"),
        region: text("region"),
        bucket: text("bucket"),
        prefix: text("prefix"),
        access_key_id: text("access_key_id"),
        secret_access_key: text("secret_access_key"),
      });
      onConnected(status.bucket ? connected(status.bucket) : undefined);
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
      // The secret is never kept in the page once it was sent, whether the bucket connected or was refused: it is
      // sealed by the control plane, or typed again for another try.
      const secret = form.elements.namedItem("secret_access_key");
      if (secret instanceof HTMLInputElement) secret.value = "";
    }
  }

  return (
    <form
      onSubmit={submit}
      onInput={(event) => {
        const text = read(event.currentTarget);
        setTyped({ bucket: text("bucket"), prefix: text("prefix") });
      }}
      aria-label="Connect a bucket"
      className="grid gap-4"
    >
      <TextField
        name="endpoint"
        label="Endpoint"
        required
        autoComplete="off"
        spellCheck={false}
        placeholder="https://s3.eu-central-1.amazonaws.com"
        description="AWS S3, DigitalOcean Spaces, Cloudflare R2, Backblaze B2 or MinIO."
        hint="Give the bucket's S3 endpoint, with https://."
      />
      <div className="grid gap-3 sm:grid-cols-2">
        <TextField
          name="bucket"
          label="Bucket"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="acme-weft"
          hint="Name the bucket."
        />
        <TextField
          name="region"
          label="Bucket region"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="eu-central-1"
          description="auto for R2."
          hint="Say the bucket's region."
        />
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <TextField
          name="access_key_id"
          label="Access key id"
          required
          autoComplete="off"
          spellCheck={false}
          hint="Paste the key's id."
        />
        <TextField
          name="secret_access_key"
          label="Secret access key"
          required
          secret
          autoComplete="off"
          spellCheck={false}
          description="Kept sealed, and never shown again."
          hint="Paste the key's secret."
        />
      </div>
      <Advanced defaults="Weft keeps everything under `weft/` in the bucket">
        <TextField
          name="prefix"
          label="Prefix"
          defaultValue="weft"
          autoComplete="off"
          spellCheck={false}
          description="Empty for the whole bucket."
        />
      </Advanced>
      <Policy bucket={typed.bucket} prefix={typed.prefix} />
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={pending}
          focusableWhenDisabled
          data-agent-confirm="The team's servers keep every build and file in the bucket."
        >
          {pending ? "Checking the bucket…" : "Connect the bucket"}
        </Button>
      </div>
      {error ? <Notice tone="error">{error}</Notice> : null}
    </form>
  );
}
