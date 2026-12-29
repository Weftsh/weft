// /docs copy. Kept beside content.ts so that file stays under the line limit.
// Paths are literals (not imported from content.ts) so this module does not form an import cycle.

/** The docs (PRD: "docs stay at /docs"): the guides for people, rendered from docs/, and the Markdown agents read. */
export const DOCS = {
  headline: "Docs",
  lead: "How to deploy on your own servers with Weft, and how to run the whole platform yourself.",
  start: {
    title: "Quick start",
    /** The end of each way: to its own section of docs/quick-start.md. */
    every: "Every step",
    hosted: {
      name: "Hosted",
      body: "Weft runs the control plane and your apps run on your servers: sign in with GitHub, connect a server, pick a repository.",
      steps: "/docs/quick-start#on-the-hosted-weft",
    },
    selfHosted: {
      name: "Self-hosted",
      body: "Free. On a fresh Ubuntu 24.04+ or Debian 13+ server, this installs the control plane and lets the server run apps too:",
      command: "curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo bash",
      steps: "/docs/quick-start#on-a-server-of-your-own",
    },
  },
  forPeople: {
    title: "Guides",
    items: [
      {
        name: "Quick start",
        href: "/docs/quick-start",
        body: "From nothing to your first app live, on the hosted Weft or on a server of your own.",
      },
      {
        name: "The guide",
        href: "/docs/guide",
        body: "Everything Weft does, with the commands that do it: servers, deploys, previews, domains, scaling, logs, jobs and files.",
      },
      {
        name: "Self-hosting",
        href: "/docs/self-hosting",
        body: "Run the whole platform yourself: one command, then GitHub sign-in, DNS, email alerts and updates.",
      },
      {
        name: "Server hygiene & patch status",
        href: "/server-hygiene",
        body: "Eight read-only host probes on servers you own, and what Weft does not claim as managed security.",
      },
    ],
  },
  forAgents: {
    title: "For coding agents, as Markdown",
    items: [
      {
        name: "Working on Weft as an agent",
        href: "/docs/agents.md",
        body: "The deploy, read, fix, redeploy and test loop.",
      },
      {
        name: "Reference",
        href: "/docs/reference.md",
        body: "Every command and MCP tool, with its HTTP route, inputs and the token it needs.",
      },
      { name: "platform.json schema", href: "/schema/platform.json", body: "Every key Weft's own deploy file takes." },
    ],
  },
  /** Above each guide's list of its sections. */
  onThisPage: "On this page",
  final: "Deploy your first app",
} as const;
