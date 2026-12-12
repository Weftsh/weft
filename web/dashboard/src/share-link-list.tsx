"use client";

// A project's share links that have not run out, as `weft share-links list` shows them (decision 0186), opened from
// their row on the Access tab above the form that makes one: each link's branch, who made it, and until when or who
// revoked it, never the link itself. One is revoked alone, in browsers that already opened it too, while the
// project's other links go on working; that cannot be undone, so it asks for the id to be typed, as a bypass
// token's revoke does.

import { call, type ShareLinkMade, type ShareLinkRecord } from "@weft/sdk";
import { Confirm, Notice, Words } from "@weft/ui";
import { useState } from "react";

import { shareLinkLine } from "./access-words.ts";
import { ShareLink } from "./share-link.tsx";
import { at } from "./when.ts";

function Row({ name, link, onRevoked }: { name: string; link: ShareLinkRecord; onRevoked: () => void }) {
  const revoke = async () => {
    await call("share_links.revoke", { name, id: link.id });
    onRevoked();
  };
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
      <div className="min-w-0">
        <p className="break-all font-mono text-sm">{link.id}</p>
        <p className="text-xs text-muted-foreground" title={`Runs out ${at(link.expires_at)}`}>
          {shareLinkLine(link)}
        </p>
      </div>
      {link.revoked_by === undefined ? (
        <Confirm
          verb="Revoke"
          subject={link.id}
          title={`Revoke ${link.id}?`}
          consequence={`Whoever has this link can no longer open ${link.branch}'s preview of ${name}, from each router's next refresh, in browsers that already opened it too. ${name}'s other links go on working. This cannot be undone.`}
          action={revoke}
        />
      ) : null}
    </li>
  );
}

/** The links and the form that makes one. A link just made is shown until it is revoked: a link that opens nothing
 * any more is not left on screen as if it did. */
export function ShareLinks({
  name,
  branch,
  links,
  error,
  onChanged,
  onListChanged,
}: {
  name: string;
  branch: string;
  links: readonly ShareLinkRecord[] | undefined;
  error: string | undefined;
  /** Share links turned off: the Access tab reads the policy again. */
  onChanged: () => void;
  /** A link made or revoked: the list is read again. */
  onListChanged: () => void;
}) {
  const [made, setMade] = useState<ShareLinkMade>();
  const shown = (link?: ShareLinkMade) => {
    setMade(link);
    if (link) onListChanged();
  };
  return (
    <div className="grid gap-4">
      {error ? <Notice tone="error">{error}</Notice> : null}
      {links?.length === 0 ? (
        <p className="text-sm">
          <Words
            text={`${name} has no share links that have not run out. Make one below, or with \`weft share ${name}\`.`}
          />
        </p>
      ) : null}
      {links?.length ? (
        <ul aria-label="Share links" className="divide-y divide-border rounded-md border border-border">
          {links.map((link) => (
            <Row
              key={link.id}
              name={name}
              link={link}
              onRevoked={() => {
                if (made?.id === link.id) setMade(undefined);
                onListChanged();
              }}
            />
          ))}
        </ul>
      ) : null}
      <ShareLink name={name} branch={branch} made={made} onMade={shown} onChanged={onChanged} />
    </div>
  );
}
