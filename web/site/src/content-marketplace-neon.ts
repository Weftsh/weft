// Self-Hosted Neon's page once it can be installed. While it is planned, content-marketplace-apps.ts has its text.

import type { MarketplaceDetail } from "./content-marketplace-details";

/** `memory` is what its template gives it, such as "512 MB". */
export const neonAvailable = (memory: string): MarketplaceDetail => ({
  description:
    "Self-Hosted Neon on Weft: Postgres 16 on a server you own, its dumps in your own S3 bucket, and DATABASE_URL set in the projects you link.",
  pitch:
    "A database on a server you already pay for. Link a project and it has DATABASE_URL. Name a bucket of yours and the dumps go there.",
  fit: "It is Postgres 16, not Neon's own software: what you know of Postgres holds, and there are no branches. It stays on the server you put it on, and any project you link reaches it by a private name.",
  vsManaged:
    "This is one server, with no copies, and a backup when you ask or on a schedule. Lose the server and you have the last dump, without what was written since. Pick managed Neon, RDS or the like when you need a standby, a branch for each preview, or somebody else to answer for it.",
  technical: {
    runs: "Postgres 16 (postgres:16-alpine) in a container on your server. A linked project signs in as the owner of the database, not as a superuser.",
    footprint: `${memory} of memory, which no app on that server is given. On disk, what you put in it.`,
    storage:
      "The data is on that server's disk. Dumps go to the S3-compatible bucket you name, and a restore puts a chosen one in the place of what is there.",
    ports:
      "5432, for linked projects alone, by the private name that DATABASE_URL holds. Never on the public internet.",
    env: "A link sets DATABASE_URL.",
  },
  steps: [
    {
      title: "Connect a server",
      body: "Sign in and add a Linux server over SSH. Weft installs itself there.",
    },
    {
      title: "Install Self-Hosted Neon",
      body: "Run the command above, or do it from the dashboard or an agent. Weft starts Postgres on that server.",
    },
    {
      title: "Link a project",
      body: "The link writes DATABASE_URL, for production alone unless you say otherwise, and deploys the project again. It never takes the place of a DATABASE_URL you set yourself.",
    },
    {
      title: "Back up and restore",
      body: "Name a bucket, and a schedule if you want one. A restore gives back the database as it was at that dump.",
    },
  ],
});
