// Turn a parsed docker-compose.yml into concrete Weft setup steps (CLI commands and notes).
// Command shapes match `bins/cli` clap: `projects create <name> --repo`, `env set <project> <key> [value]`,
// `deploy [project]`.

import type { ComposeFile, ComposeService } from "./parse.ts";

export interface WeftConversion {
  project_name: string;
  commands: string[];
  services: {
    name: string;
    role: "web" | "worker" | "data" | "unknown";
    ports: number[];
    notes: string[];
  }[];
  notes: string[];
  platform_json_snippet: string;
}

const DATA_IMAGES = /postgres|mysql|mariadb|mongo|redis|valkey|memcached|elastic|rabbitmq|kafka/i;

/** Placeholder GitHub repo for `weft projects create --repo` (required by clap). */
export const REPO_PLACEHOLDER = "owner/repo";

function hostPort(mapping: string): number | null {
  // "8080:80", "127.0.0.1:8080:80", "80", "8080:80/tcp"
  const cleaned = mapping.replace(/\/\w+$/, "");
  const parts = cleaned.split(":");
  const host = parts.length === 1 ? parts[0] : parts.length === 2 ? parts[0] : parts[1];
  const n = Number(host);
  return Number.isFinite(n) && n > 0 ? n : null;
}

function containerPort(mapping: string): number | null {
  const cleaned = mapping.replace(/\/\w+$/, "");
  const parts = cleaned.split(":");
  const target = parts[parts.length - 1];
  const n = Number(target);
  return Number.isFinite(n) && n > 0 ? n : null;
}

function roleOf(service: ComposeService): "web" | "worker" | "data" | "unknown" {
  if (service.image && DATA_IMAGES.test(service.image)) return "data";
  if (service.ports.length > 0 || service.expose.length > 0) return "web";
  if (service.command && /worker|sidekiq|celery|bull|queue|cron/i.test(service.command)) return "worker";
  if (/worker|sidekiq|celery|bull|queue|cron/i.test(service.name)) return "worker";
  if (service.image || service.build) return "unknown";
  return "unknown";
}

function projectName(services: ComposeService[]): string {
  const web = services.find((s) => roleOf(s) === "web");
  const base = (web ?? services[0])?.name ?? "app";
  return (
    base
      .replace(/[^a-zA-Z0-9-]+/g, "-")
      .replace(/^-|-$/g, "")
      .toLowerCase() || "app"
  );
}

function lowestExposedPort(services: ComposeService[]): number | null {
  const ports: number[] = [];
  for (const service of services) {
    for (const p of service.ports) {
      const host = hostPort(p);
      if (host !== null) ports.push(host);
    }
    for (const p of service.expose) {
      const n = Number(p);
      if (Number.isFinite(n) && n > 0) ports.push(n);
    }
  }
  if (ports.length === 0) return null;
  return Math.min(...ports);
}

/** Quote a value for a POSIX shell (empty → `''`). */
export function shellQuote(value: string): string {
  if (value === "") return "''";
  if (/^[A-Za-z0-9_./:@%+=,-]+$/.test(value)) return value;
  return `'${value.replace(/'/g, `'\\''`)}'`;
}

/** Convert a parsed compose file into Weft project commands and notes. */
export function convertCompose(file: ComposeFile, nameOverride?: string): WeftConversion {
  const notes = [...file.warnings];
  const name = nameOverride?.trim() || projectName(file.services);
  const commands: string[] = [`weft projects create ${shellQuote(name)} --repo ${REPO_PLACEHOLDER}`];
  const seenEnvKeys = new Set<string>();
  const withoutValue = new Set<string>();

  const pushEnv = (key: string, value: string) => {
    if (seenEnvKeys.has(key)) return;
    if (value === "") {
      withoutValue.add(key);
      return;
    }
    seenEnvKeys.add(key);
    commands.push(`weft env set ${shellQuote(name)} ${key} ${shellQuote(value)}`);
  };

  const services = file.services.map((service) => {
    const role = roleOf(service);
    const ports = service.ports.map(hostPort).filter((n): n is number => n !== null);
    const serviceNotes: string[] = [];

    if (role === "data") {
      serviceNotes.push(
        "Managed data image: run Postgres/Redis on your VPS or Marketplace app, then point DATABASE_URL / REDIS_URL at it. Weft does not start sibling database containers from compose.",
      );
      notes.push(
        `${service.name}: treat as external data — provision beside Weft, do not expect compose volumes to migrate automatically.`,
      );
    } else if (role === "web") {
      const listen = service.ports.map(containerPort).find((n) => n !== null) ?? ports[0];
      if (listen) {
        serviceNotes.push(`Map the process to listen on PORT (compose container port ${listen}).`);
        pushEnv("PORT", String(listen));
      } else {
        serviceNotes.push("Expose a web port and listen on Weft's PORT.");
      }
    } else if (role === "worker") {
      serviceNotes.push("Model as a worker process (no public port) in platform.json / Procfile.");
    }

    if (service.healthcheck?.test) {
      serviceNotes.push(`Healthcheck from compose: ${service.healthcheck.test}`);
    }
    if (service.volumes.length > 0) {
      serviceNotes.push(
        `Volumes (${service.volumes.join(", ")}): use object storage or a persistent disk on the server — Weft containers do not keep anonymous compose volumes.`,
      );
      notes.push(`${service.name}: volumes need an explicit persistence plan.`);
    }
    if (service.depends_on.length > 0) {
      serviceNotes.push(`Depends on: ${service.depends_on.join(", ")} (start order is your app's concern on Weft).`);
    }

    // App env only — skip data-container vars (POSTGRES_PASSWORD, etc.).
    if (role !== "data") {
      for (const [key, value] of Object.entries(service.environment)) {
        if (key === "PORT") continue;
        pushEnv(key, value);
      }
    }

    return { name: service.name, role, ports, notes: serviceNotes };
  });

  // `weft env set` refuses a new variable with an empty value.
  for (const key of withoutValue) {
    if (!seenEnvKeys.has(key))
      notes.push(`${key} has no value in compose, so there is no command for it: set it yourself.`);
  }

  const lowest = lowestExposedPort(file.services);
  if (lowest !== null) {
    notes.push(`Lowest exposed host port in compose: ${lowest} (Weft routes by hostname; apps still listen on PORT).`);
  } else {
    notes.push("No host ports found — set PORT for the web process Weft should route.");
  }
  notes.push(`Replace --repo ${REPO_PLACEHOLDER} with your GitHub owner/name before running create.`);

  const web = services.filter((s) => s.role === "web");
  const workers = services.filter((s) => s.role === "worker");
  const processes: Record<string, string> = {};
  if (web[0]) processes.web = "npm start";
  for (const worker of workers) {
    processes[worker.name.replace(/[^a-zA-Z0-9]+/g, "_") || "worker"] = "npm run worker";
  }

  const platform = {
    $schema: "https://weft.sh/schema/platform.json",
    processes: Object.keys(processes).length > 0 ? processes : { web: "npm start" },
  };

  commands.push(`# Deploy from the linked repo once the Dockerfile or build is ready`);
  commands.push(`weft deploy ${shellQuote(name)}`);

  if (file.services.some((s) => s.build)) {
    notes.push("Services with build: keep a Dockerfile at the repo root (or set the build context Weft should use).");
  }
  if (file.services.some((s) => s.image && !DATA_IMAGES.test(s.image))) {
    notes.push("Image-only app services can deploy as Dockerfile/image apps on Weft; pin digests in production.");
  }

  return {
    project_name: name,
    commands,
    services,
    notes,
    platform_json_snippet: `${JSON.stringify(platform, null, 2)}\n`,
  };
}

export const COMPOSE_EXAMPLES: Record<string, string> = {
  "node-api": `services:
  api:
    build: .
    ports:
      - "3000:3000"
    environment:
      NODE_ENV: production
      DATABASE_URL: postgres://app:secret@db:5432/app
    depends_on:
      - db
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:3000/health"]
      interval: 30s
      timeout: 5s
      retries: 3
  worker:
    build: .
    command: npm run worker
    environment:
      DATABASE_URL: postgres://app:secret@db:5432/app
    depends_on:
      - db
  db:
    image: postgres:16
    environment:
      POSTGRES_PASSWORD: secret
    volumes:
      - pgdata:/var/lib/postgresql/data
volumes:
  pgdata:
`,
  "static-redis": `services:
  web:
    image: nginx:alpine
    ports:
      - "8080:80"
  cache:
    image: redis:7-alpine
    ports:
      - "6379:6379"
`,
};
