// Handcrafted deep copy per Marketplace catalog id. Imported by content-marketplace-details.ts.

import type { MarketplaceDetail } from "./content-marketplace-details";

/** The steps for an app with nothing of its own to say yet. `reached` is false for one no app connects to. */
const plannedSteps = (name: string, reached = true): MarketplaceDetail["steps"] => [
  {
    title: "Today: deploy your app",
    body: "Sign in with GitHub, connect a Linux server over SSH and deploy. That much works now.",
  },
  ...(reached
    ? [
        {
          title: "Today: use one you already have",
          body: `If you run or rent ${name} elsewhere, set what your app needs to reach it in the project's Variables.`,
        },
        {
          title: `Then: ${name} beside it`,
          body: "You will install it on your server and link it to a project. The link will write the variables your app reads, for production alone unless you say otherwise, and deploy it again.",
        },
      ]
    : [
        {
          title: `Then: ${name} beside it`,
          body: "You will install it on a server you connected, from the dashboard, the CLI or an agent.",
        },
      ]),
];

export const MARKETPLACE_DETAILS: Record<string, MarketplaceDetail> = {
  neon: {
    description:
      "Self-Hosted Neon, planned for Weft: Postgres 16 on your VPS, its dumps in your own S3 bucket, and DATABASE_URL set in linked projects.",
    pitch:
      "Managed Postgres bills grow with every preview. Put Postgres on the same VPS you already pay for, back it up to your own S3, and link it: DATABASE_URL will be set for you.",
    fit: "A single boring VPS (or a small pool) already runs your app. Self-Hosted Neon keeps the database next to that compute: low latency, no egress surprise, backups in a bucket you own. You will install it, link it and restore it from Weft, without a second vendor's control plane.",
    vsManaged:
      "Pick managed Neon, RDS or similar when you need multi-region replicas, branch-per-PR databases, or a team that will not touch Postgres ops. Pick Self-Hosted Neon on Weft when the database is a commodity beside your app, you already run Linux, and you want BYO-S3 backups under your own IAM, not another SaaS invoice.",
    technical: {
      runs: "Postgres 16 (postgres:16-alpine) in a Weft-managed container on your server.",
      footprint:
        "Plan ~512 MB–1 GB RAM and a few GB of local disk for WAL and data files on a quiet app; size up with traffic. CPU stays modest until analytics-heavy queries arrive.",
      storage:
        "Data directory on the server disk. Scheduled and on-demand backups will go to your team's S3-compatible bucket (BYO-S3), and a restore will read a kept dump back.",
      ports:
        "Listens on container port 5432 inside the server network. Not published on the public internet: linked apps will reach it by a private name, which DATABASE_URL holds.",
      env: "A link will set DATABASE_URL. Optional config: database name (default neondb) created on first start.",
    },
    steps: [
      {
        title: "Connect a server and a bucket",
        body: "Sign in, add a Linux server over SSH, and attach the team's object store so BYO-S3 backups have somewhere to land.",
      },
      {
        title: "Install Self-Hosted Neon",
        body: "You will create it from the Marketplace in the dashboard, the CLI or an agent, and Weft will start Postgres on that server.",
      },
      {
        title: "Link into your project",
        body: "The link will write DATABASE_URL, for production alone unless you say otherwise, and deploy the project again. It never takes the place of a DATABASE_URL you set yourself.",
      },
      {
        title: "Back up and restore",
        body: "Dumps will go to your bucket on a schedule or when you ask, and a restore will read a chosen one back into the database.",
      },
    ],
  },
  logto: {
    description:
      "Logto, planned for Weft: open-code auth and user management on your own servers, wired beside apps you deploy.",
    pitch: "Own the identity plane. Logto gives sign-in, users and APIs without renting another auth SaaS.",
    fit: "Auth belongs next to the apps it protects. On Weft, Logto runs on the same fleet, so session traffic stays on your network and keys never leave your servers.",
    vsManaged:
      "Use Auth0, Clerk or Cognito when you want a fully managed IdP and compliance paperwork out of the box. Use Logto on Weft when you want open-code auth on infrastructure you already operate.",
    technical: {
      runs: "Logto container on your VPS. Expect a small Postgres or embedded store beside it.",
      footprint: "Typically a few hundred MB of RAM plus storage for users and sessions.",
      storage: "Identity data on disk or a linked database; back up with the rest of the server or Marketplace DB.",
      ports: "HTTPS admin and OIDC endpoints on private ports Weft publishes only as your network allows.",
      env: "Will inject OIDC client URLs and secrets into linked projects.",
    },
    steps: plannedSteps("Logto"),
  },
  authentik: {
    description: "Authentik, planned for Weft: self-hosted identity provider and SSO for apps on servers you own.",
    pitch: "SSO for the stack you already run, with Authentik as the IdP on your Weft servers.",
    fit: "Teams with many internal apps need one login. Authentik on Weft keeps that IdP on the same VPS pool, not a third-party tenant.",
    vsManaged:
      "Okta or Google Workspace SSO win when identity is company-wide IT. Authentik on Weft wins when the IdP is part of the product stack you deploy yourself.",
    technical: {
      runs: "Authentik workers and server containers, usually with Postgres and Redis/Valkey beside them.",
      footprint: "Plan 1 GB+ RAM for a small org; grow with applications and flows.",
      storage: "Postgres for config and users; media on local or object storage.",
      ports: "HTTPS for the UI and flows; outbox to apps over your private network.",
      env: "Linked projects receive issuer URL and client credentials when wiring lands.",
    },
    steps: plannedSteps("Authentik"),
  },
  valkey: {
    description:
      "Valkey, planned for Weft: Redis-compatible cache and queues on your VPS, for apps that read REDIS_URL.",
    pitch:
      "Cache and queues without a managed Redis bill. Valkey speaks the Redis protocol, on RAM you already pay for.",
    fit: "Almost every serious app wants a fast ephemeral store. Valkey on the same server (or a sibling) keeps latency low.",
    vsManaged:
      "Use Elasticache or Redis Cloud for multi-AZ failover you do not want to operate. Use Valkey on Weft for single-region apps where a VPS already has spare RAM.",
    technical: {
      runs: "Valkey container, Redis protocol compatible.",
      footprint: "RAM-bound: size the instance to your working set; start small for sessions and job queues.",
      storage: "Optional AOF/RDB on disk; treat as ephemeral unless you configure persistence.",
      ports: "6379 inside the server network; not exposed publicly by default.",
      env: "Will inject REDIS_URL (and siblings) into linked projects, the names the starter reads.",
    },
    steps: plannedSteps("Valkey"),
  },
  garage: {
    description:
      "Garage, planned for Weft: S3-compatible object storage across your own servers, for teams that want buckets without AWS.",
    pitch: "S3 API, your disks. Garage spreads object storage across the Weft servers you already run.",
    fit: "When the team's 'bucket' should live on the same machines as the apps, Garage keeps bytes local and the S3 API familiar.",
    vsManaged:
      "Prefer AWS S3, R2 or Spaces when durability and global fetch matter more than co-location. Prefer Garage when object storage is part of a self-hosted island.",
    technical: {
      runs: "Garage nodes on your servers, S3-compatible API.",
      footprint: "Disk-heavy; CPU light. Plan capacity for replicas you choose.",
      storage: "Local disks with Garage's replication; Weft will keep its credentials sealed.",
      ports: "S3 API and admin ports on the private network.",
      env: "Access key, secret and endpoint, which a link will set.",
    },
    steps: plannedSteps("Garage"),
  },
  seaweedfs: {
    description: "SeaweedFS, planned for Weft: distributed object and file storage on servers you bring to Weft.",
    pitch: "Distributed files and objects for workloads that outgrow a single disk.",
    fit: "Large blob or file workloads on Weft servers can stay on SeaweedFS instead of shipping every byte to a public cloud.",
    vsManaged:
      "Managed object stores win for infinite scale and ops-free durability. SeaweedFS wins when you already have disks and want POSIX-ish or S3-ish access close to compute.",
    technical: {
      runs: "Master, volume and filer processes.",
      footprint: "Disk-first; masters stay small, volumes hold the data.",
      storage: "Volume servers on local disks; replicate per your topology.",
      ports: "Filer and S3 gateways on private ports.",
      env: "Endpoint and credentials for linked apps.",
    },
    steps: plannedSteps("SeaweedFS"),
  },
  lago: {
    description:
      "Lago, planned for Weft: usage-based billing and metering on your servers, wired for Weft apps that meter usage.",
    pitch: "Meter usage where the product runs. Lago keeps billing events on your stack.",
    fit: "Usage billing should not require a second cloud account. Lago on Weft sits beside the API that emits events.",
    vsManaged:
      "Stripe Billing or Metronome fit when finance wants a hosted ledger. Lago fits when metering is open-code and lives next to your API.",
    technical: {
      runs: "Lago API and workers, typically with Postgres and a queue.",
      footprint: "Moderate RAM; grows with event volume.",
      storage: "Postgres for customers, plans and events.",
      ports: "API HTTPS internally; webhooks out to your apps.",
      env: "LAGO_* keys, which a link will set under the names the starter reads.",
    },
    steps: plannedSteps("Lago"),
  },
  svix: {
    description: "Svix, planned for Weft: deliver, retry and verify outbound webhooks from apps on your own servers.",
    pitch: "Outbound webhooks from your own servers: delivery, retries and verification without writing another queue.",
    fit: "Every B2B API eventually sends webhooks. Svix on Weft would send them from beside the apps that emit events, and try again when one fails.",
    vsManaged:
      "Homegrown HTTP posts fail silently under load. A hosted webhook product works if you accept another vendor. Svix on Weft keeps delivery on your servers with the same operational model as the rest of Marketplace.",
    technical: {
      runs: "Svix server components with durable queues.",
      footprint: "CPU and RAM scale with fan-out; start small for low volume.",
      storage: "Delivery state and endpoints in its datastore; back up with the server.",
      ports: "API and dashboard on private HTTPS; egress to customer endpoints.",
      env: "SVIX_* auth tokens, which a link will set under the names the starter reads.",
    },
    steps: plannedSteps("Svix"),
  },
  umami: {
    description:
      "Umami, planned for Weft: privacy-friendly web analytics on your VPS, without shipping pageviews to a third party.",
    pitch: "Pageviews that stay on your servers. Umami is analytics without the surveillance tax.",
    fit: "Marketing and product still need counts. Umami on Weft keeps the tracker on the same fleet as the site.",
    vsManaged:
      "Plausible Cloud or GA when you want zero ops. Umami when privacy and co-location matter more than a hosted dashboard.",
    technical: {
      runs: "Umami Node app with Postgres.",
      footprint: "Small for low traffic; disk grows with event retention.",
      storage: "Postgres for hits; prune retention yourself.",
      ports: "Tracker script and dashboard over HTTPS.",
      env: "Website ID and API URL for apps that embed the script.",
    },
    steps: plannedSteps("Umami"),
  },
  "plausible-ce": {
    description: "Plausible CE, planned for Weft: community-edition web analytics self-hosted on servers you own.",
    pitch: "Plausible's privacy-first analytics, Community Edition, on your Weft servers.",
    fit: "If you already like Plausible's product shape, CE on Weft keeps the same UX on your infrastructure.",
    vsManaged: "Plausible Cloud is simpler. CE on Weft is for teams that must keep analytics in-house.",
    technical: {
      runs: "Plausible CE stack with its usual ClickHouse/Postgres companions.",
      footprint: "Heavier than Umami; size for ClickHouse if enabled.",
      storage: "Event store on disk; plan retention.",
      ports: "Ingest and dashboard HTTPS.",
      env: "Site domain and ingest URL for the snippet.",
    },
    steps: plannedSteps("Plausible CE"),
  },
  glitchtip: {
    description: "GlitchTip, planned for Weft: Sentry-compatible error tracking on your own servers via Weft.",
    pitch: "Exceptions without a Sentry invoice. GlitchTip speaks the Sentry protocol on your VPS.",
    fit: "Error tracking belongs next to the app that throws. GlitchTip on Weft keeps stack traces on your disk.",
    vsManaged:
      "Sentry SaaS wins for massive volume and integrations. GlitchTip wins for Sentry-compatible SDKs on a budget you control.",
    technical: {
      runs: "GlitchTip web and workers with Postgres and optional Redis/Valkey.",
      footprint: "Moderate; grows with event rate and retention.",
      storage: "Events in Postgres/object store per config.",
      ports: "Ingest DSN endpoint and UI on private HTTPS.",
      env: "A Sentry-compatible SENTRY_DSN, which a link will set.",
    },
    steps: plannedSteps("GlitchTip"),
  },
  "uptime-kuma": {
    description:
      "Uptime Kuma, planned for Weft: uptime checks and status pages running on servers you already operate.",
    pitch: "Know when production blinks: monitors and status pages on your Weft host.",
    fit: "External uptime services are fine; Kuma on Weft is for teams that want the monitor inside the same trust boundary as the apps.",
    vsManaged:
      "Pingdom or Better Stack when you need outside-in checks from many regions. Kuma when a single region and self-hosting are enough.",
    technical: {
      runs: "Uptime Kuma container.",
      footprint: "Light CPU/RAM; disk for history.",
      storage: "SQLite or configured DB on local disk.",
      ports: "Dashboard HTTPS; probes egress to your targets.",
      env: "Status page URL for linking from docs or marketing.",
    },
    steps: plannedSteps("Uptime Kuma"),
  },
  meilisearch: {
    description:
      "Meilisearch, planned for Weft: typo-tolerant full-text search on your VPS beside the apps that query it.",
    pitch: "Search that feels instant, running next to your API, not in a separate search SaaS.",
    fit: "Product search and docs search hate round-trips. Meilisearch on Weft keeps indexes on your own servers, as near the API as you put them.",
    vsManaged:
      "Algolia or hosted Meilisearch when ops and global PoPs matter. Self-hosted Meilisearch when the corpus is yours and latency to your API matters most.",
    technical: {
      runs: "Meilisearch binary/container.",
      footprint: "RAM scales with index size; SSD preferred.",
      storage: "Index files on disk; snapshot for backup.",
      ports: "7700 HTTP API privately.",
      env: "MEILI_HOST and master key for linked apps.",
    },
    steps: plannedSteps("Meilisearch"),
  },
  typesense: {
    description:
      "Typesense, planned for Weft: instant search engine self-hosted on Weft for apps that need fast typo-tolerant queries.",
    pitch: "Instant search UX with Typesense on the servers you already pay for.",
    fit: "Same story as Meilisearch: co-locate search with the API on Weft when managed search cost or latency is the pain.",
    vsManaged:
      "Typesense Cloud when you want someone else to run HA. Typesense on Weft when a single-region cluster on your VPS is enough.",
    technical: {
      runs: "Typesense server.",
      footprint: "RAM for indexes; disk for durability.",
      storage: "Data directory on disk; replicate if you add nodes later.",
      ports: "8108 API privately.",
      env: "TYPESENSE_API_KEY and host for clients.",
    },
    steps: plannedSteps("Typesense"),
  },
  n8n: {
    description: "n8n, planned for Weft: workflow automation on your servers, connected to the apps Weft deploys.",
    pitch: "Automations that can reach private APIs, with n8n beside the services it orchestrates.",
    fit: "Workflows often call URLs that only your own servers can reach. n8n on Weft would run among them, instead of punching holes for a cloud automation host.",
    vsManaged:
      "n8n Cloud or Zapier when connectors and zero ops matter. Self-hosted n8n when workflows must touch private Weft apps.",
    technical: {
      runs: "n8n main and optional workers.",
      footprint: "Moderate RAM; grows with concurrent executions.",
      storage: "Workflow DB on disk or Postgres.",
      ports: "Editor and webhook URLs on HTTPS you expose deliberately.",
      env: "Webhook base URL and encryption key for linked use.",
    },
    steps: plannedSteps("n8n"),
  },
  inngest: {
    description:
      "Inngest, planned for Weft: event-driven background jobs and workflows self-hosted next to your Weft apps.",
    pitch: "Durable functions and event jobs without shipping every event to a public queue SaaS.",
    fit: "Background work that must stay close to the API benefits from Inngest on the same Weft fleet.",
    vsManaged: "Inngest Cloud for managed durability. Self-hosted when event payloads cannot leave your servers.",
    technical: {
      runs: "Inngest server with a backing store.",
      footprint: "Depends on event rate; start small.",
      storage: "Event and run state on configured storage.",
      ports: "Dev/server API privately; apps register handlers.",
      env: "INNGEST_EVENT_KEY / signing keys for apps.",
    },
    steps: plannedSteps("Inngest"),
  },
  "trigger-dev": {
    description:
      "Trigger.dev, planned for Weft: TypeScript background jobs on your servers, for apps deployed with Weft.",
    pitch: "TypeScript jobs with a proper runner, on the VPS your Weft app already uses.",
    fit: "TS-heavy stacks want Trigger.dev's DX without a separate cloud. Weft is where the web app already lives.",
    vsManaged:
      "Trigger.dev Cloud when you want their hosted runners. Self-hosted when jobs must stay on your machines.",
    technical: {
      runs: "Trigger.dev worker/supervisor.",
      footprint: "CPU for job concurrency; RAM per worker.",
      storage: "Job metadata in its store; artifacts on disk/S3.",
      ports: "API and worker connections privately.",
      env: "TRIGGER_API_URL and secrets for the SDK.",
    },
    steps: plannedSteps("Trigger.dev"),
  },
  soketi: {
    description:
      "Soketi, planned for Weft: self-hosted Pusher-compatible WebSockets for realtime features on your VPS.",
    pitch: "Realtime without Pusher's meter. Soketi speaks the familiar protocol on Weft.",
    fit: "Presence, notifications and live UI need a socket server nearby. Soketi on Weft keeps that hop short.",
    vsManaged: "Pusher or Ably for global fan-out. Soketi when one region and Pusher-compatible clients are enough.",
    technical: {
      runs: "Soketi Node process.",
      footprint: "RAM scales with connections; CPU for fan-out.",
      storage: "Mostly ephemeral; config on disk.",
      ports: "WebSocket/HTTP ports privately or via the router.",
      env: "PUSHER_* compatible keys for clients.",
    },
    steps: plannedSteps("Soketi"),
  },
  listmonk: {
    description: "Listmonk, planned for Weft: self-hosted newsletters and mailing lists on servers you own.",
    pitch: "Own the subscriber list. Listmonk sends campaigns from your Weft server.",
    fit: "Email lists are sensitive. Listmonk on Weft keeps subscribers next to the product DB you already trust.",
    vsManaged:
      "Mailchimp or Resend Audiences when you want hosted ESP UX. Listmonk when the list must stay in-house and you bring SMTP.",
    technical: {
      runs: "Listmonk with Postgres.",
      footprint: "Light UI; sending rate limited by your SMTP.",
      storage: "Subscribers and campaigns in Postgres.",
      ports: "Admin UI HTTPS; SMTP egress you configure.",
      env: "API username/token for transactional triggers.",
    },
    steps: plannedSteps("Listmonk"),
  },
  gotenberg: {
    description: "Gotenberg, planned for Weft: PDF and document conversion API on your VPS for Weft-deployed apps.",
    pitch: "HTML to PDF without a SaaS converter. Gotenberg as a private API beside your app.",
    fit: "Invoice PDFs and exports should not leave your network. Your API would reach Gotenberg by a private name on your own servers, not over the public internet.",
    vsManaged:
      "Cloud convert APIs when volume is spiky and ops staff thin. Gotenberg when documents are sensitive or latency to convert matters.",
    technical: {
      runs: "Gotenberg container with Chromium.",
      footprint: "Chromium-heavy: plan 1 GB+ RAM per concurrent render.",
      storage: "Ephemeral temp files; no durable store required.",
      ports: "HTTP API privately (often 3000).",
      env: "GOTENBERG_URL for linked services.",
    },
    steps: plannedSteps("Gotenberg"),
  },
  "actions-runner": {
    description:
      "GitHub Actions runner, planned for Weft: self-hosted runners on your Weft servers for private CI capacity.",
    pitch: "CI minutes on hardware you already pay for: Actions runners beside the apps they build.",
    fit: "Builds that need private network access or fat caches belong on your Weft servers, not only GitHub-hosted runners.",
    vsManaged:
      "GitHub-hosted runners for convenience. Self-hosted when you need bigger machines, private deps, or cost control on heavy jobs.",
    technical: {
      runs: "actions/runner registered to your org/repo.",
      footprint: "Match the jobs: Node builds want CPU and disk cache.",
      storage: "Work directories and caches on local disk; clean up between jobs.",
      ports: "Outbound to GitHub only; no inbound required.",
      env: "Runner labels and registration token managed at provision time.",
    },
    steps: plannedSteps("GitHub Actions runner", false),
  },
};
