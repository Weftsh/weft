// A private project's address (decision 0167), where a public project's link would be: the name the projects in its
// networks reach it at, which no browser outside them could open, so it is words to copy into their code, not a link.

import { Badge } from "@weft/ui";

export function PrivateAddress({ url }: { url: string }) {
  return (
    <span className="flex min-w-0 items-center gap-2 text-sm">
      <Badge>Private</Badge>
      <span className="truncate font-mono text-muted-foreground">{url}</span>
    </span>
  );
}
