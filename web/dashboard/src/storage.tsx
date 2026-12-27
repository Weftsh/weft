"use client";

// The team's own bucket on the Servers page (decision 0046): where its servers keep their builds, so an app moves to
// another server without building again. The heading says where builds are kept now; its button opens the form
// that connects a bucket (or another one, which replaces it). A connected bucket shows where it is and the key's id,
// never the secret, shows the policy its key needs, and is disconnected once its name is typed. The form loads when it is opened. A bucket that has
// stopped answering a server says so above it, server by server (decision 0169).

import { call, type StorageStatus } from "@weft/sdk";
import { Card, Confirm } from "@weft/ui";

import { later } from "./later.tsx";
import { NotRead } from "./old-answer.tsx";
import { Reveal } from "./reveal.tsx";
import { kept, place } from "./storage-words.ts";
import type { Read } from "./use-operation.ts";

const ConnectStorage = later(() => import("./connect-storage.tsx").then((m) => m.ConnectStorage));
// The key's policy, as the form writes it while a bucket is typed, for the bucket already connected: loaded when opened.
const Policy = later(() => import("./connect-storage.tsx").then((m) => m.Policy), true);
const BucketDegraded = later(() => import("./bucket-degraded.tsx").then((m) => m.BucketDegraded), true);

export function Storage({ read, onChanged }: { read: Read<StorageStatus>; onChanged: () => void }) {
  if (read.error) return <NotRead read={read} what="the storage" />;
  if (!read.data) return null;
  const { bucket, degraded } = read.data;
  const disconnect = async () => {
    await call("storage.disconnect", {});
    onChanged();
  };
  return (
    <section aria-labelledby="storage-heading" className="grid gap-3">
      <Reveal
        quiet
        heading={
          // Grows beside the button, so the button stays on the heading's line until the screen is narrow.
          <div className="grid min-w-0 flex-1 basis-80 gap-1">
            <h2 id="storage-heading" className="text-base font-semibold">
              Storage
            </h2>
            <p className="text-sm text-muted-foreground">{kept(bucket)}</p>
          </div>
        }
        action={bucket ? "Use another bucket" : "Connect a bucket"}
      >
        {(done) => (
          <Card>
            <ConnectStorage
              onConnected={(said) => {
                onChanged();
                done(said);
              }}
            />
          </Card>
        )}
      </Reveal>
      {bucket && degraded.length > 0 ? <BucketDegraded servers={degraded} /> : null}
      {bucket ? (
        <div
          aria-label="The team's bucket"
          role="group"
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-card px-4 py-3"
        >
          <dl className="grid min-w-0 grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
            <dt className="text-muted-foreground">Bucket</dt>
            <dd className="min-w-0 break-all font-mono">{place(bucket)}</dd>
            <dt className="text-muted-foreground">Endpoint</dt>
            <dd className="min-w-0 break-all font-mono">
              {bucket.endpoint} <span className="text-muted-foreground">{bucket.region}</span>
            </dd>
            {/* Left out of what a browser keeps between visits (decision 0263): there once the bucket is read anew. */}
            {bucket.access_key_id ? (
              <>
                <dt className="text-muted-foreground">Access key</dt>
                <dd className="min-w-0 break-all font-mono">{bucket.access_key_id}</dd>
              </>
            ) : null}
          </dl>
          <Confirm
            verb="Disconnect"
            subject={bucket.bucket}
            title={`Disconnect ${bucket.bucket}?`}
            consequence="Weft forgets the key, and servers keep new builds on their own disk. What is in the bucket stays there."
            action={disconnect}
          />
        </div>
      ) : null}
      {bucket ? (
        <div className="min-w-0 rounded-lg border border-border bg-card px-4 py-3">
          <Policy bucket={bucket.bucket} prefix={bucket.prefix} />
        </div>
      ) : null}
    </section>
  );
}
