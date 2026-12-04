// The way from a build that waits for a server to the servers page, where a server is connected, or told to take
// more, so the build starts. It sits above a row's own stretched link, so both can be clicked.

import { SERVERS_HREF } from "./links.ts";

export function ToServers() {
  return (
    <a href={SERVERS_HREF} className="relative font-medium text-accent underline-offset-4 hover:underline">
      See servers
    </a>
  );
}
