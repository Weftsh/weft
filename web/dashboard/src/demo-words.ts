// What each page and tab is for that the demo has no samples of (decision 2439).

import type { LeftOut } from "./demo.ts";

export const PURPOSE: Readonly<Record<LeftOut, { readonly title: string; readonly what: string }>> = {
  variables: {
    title: "Variables",
    what: "What your app reads from its environment, such as a database's address or an API key. Each is set for production, for previews or for both, and its value is never shown here again.",
  },
  domains: {
    title: "Domains",
    what: "Addresses of your own, such as www.example.com. Weft says which DNS record to make, checks it, and sets up HTTPS.",
  },
  access: {
    title: "Access",
    what: "Who can open the project. Previews are for your team until you let others in, and production is public unless you ask for sign-in there too.",
  },
  settings: {
    title: "Settings",
    what: "How the project deploys, builds and runs: its production branch, its build command, its memory, and when it freezes. It is stopped and deleted here too.",
  },
  Marketplace: {
    title: "Marketplace",
    what: "Databases and other services to run on your own servers, beside your apps.",
  },
  Networks: {
    title: "Networks",
    what: "The projects in one network reach each other at http://<project>.internal, and no other app reaches them that way.",
  },
  Team: {
    title: "Team",
    what: "Who is on your team, the tokens your agents use, and who changed what. Your team's servers and projects are its own: no other team sees them.",
  },
};
