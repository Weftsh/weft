"use client";

// DigitalOcean firewall tags on a connected account (decision 0201): copyable tags for Managed Postgres,
// Redis/Valkey and Cloud Firewall trusted sources, so access survives Weft scaling servers up and down.

import { Button } from "@weft/ui";
import { useState } from "react";

function CopyTag({ tag }: { tag: string }) {
  const [copied, setCopied] = useState<boolean>();
  async function copy() {
    try {
      await navigator.clipboard.writeText(tag);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }
  return (
    <span className="inline-flex min-w-0 flex-wrap items-center gap-2">
      <code className="min-w-0 break-all font-mono text-xs">{tag}</code>
      <Button size="sm" variant="secondary" onClick={copy} aria-label={`Copy DigitalOcean tag ${tag}`}>
        Copy
      </Button>
      <span role="status" className="text-xs text-muted-foreground">
        {copied === true ? "Copied." : null}
        {copied === false ? "Not copied: select it and copy it yourself." : null}
      </span>
    </span>
  );
}

/** Tags to add once in DigitalOcean trusted sources; only shown when the API names them. */
export function DoFirewallTags({ tags }: { tags: readonly string[] }) {
  if (!tags.length) return null;
  return (
    <div className="grid gap-2 rounded-md bg-muted px-3 py-2" aria-label="DigitalOcean firewall tags">
      <p className="text-sm">
        Add these tags to DigitalOcean Managed Postgres, Redis/Valkey, or Cloud Firewall trusted sources so DB access
        keeps working as Weft scales servers up and down.
      </p>
      <ul className="grid gap-2">
        {tags.map((tag) => (
          <li key={tag}>
            <CopyTag tag={tag} />
          </li>
        ))}
      </ul>
    </div>
  );
}
