// A compose file as Weft runs it: one project for each app in it, the Dockerfiles that say how each starts, the
// commands that make them, and in words what stays behind. Each command is one the CLI takes as it is written
// (`convert.test.ts` holds them to its rules).

import { inOnePaste, projectName, REPO_PLACEHOLDER, repository, shellQuote } from "../common/commands.ts";
import type { ComposeFile, Service } from "./parse.ts";
import { filledIn, hosts, settle, type Became } from "./variables.ts";

/** A service of the file, and what becomes of it. */
export interface Row {
  service: string;
  /** The project it becomes, or none where it stays behind. */
  project?: string;
  becomes: string;
  notes: string[];
}

/** A file to commit before the first deploy. */
export interface NewFile {
  path: string;
  /** The file it starts as a copy of, when the visitor's own Dockerfile is what it changes. */
  copyOf?: string;
  lines: string;
}

/** A variable whose value the visitor types when its command asks. */
export interface Asked {
  project: string;
  name: string;
  why: string;
}

export interface Conversion {
  rows: Row[];
  files: NewFile[];
  /** Every command, as one paste. */
  commands: string;
  asked: Asked[];
  left: string[];
  projects: number;
}

/** What a compose file runs beside its apps and Weft does not: named by an image's last part. */
const DATA = new Set(
  (
    "postgres postgresql postgis pgvector timescaledb mysql mariadb mongo mongodb redis redis-stack redis-stack-server " +
    "valkey keydb dragonfly memcached elasticsearch opensearch meilisearch typesense qdrant weaviate clickhouse " +
    "clickhouse-server cassandra couchdb couchbase influxdb neo4j rabbitmq kafka zookeeper nats minio etcd consul vault"
  ).split(" "),
);
/** Images whose work Weft's router does. */
const PROXIES = new Set(["traefik", "caddy", "nginx-proxy", "nginx-proxy-manager", "certbot", "acme-companion"]);

/** `ghcr.io/acme/postgres:16@sha256:...` is `postgres`. */
function imageName(image: string): string {
  return (image.split("@")[0]!.split("/").at(-1) ?? "").split(":")[0]!.toLowerCase();
}

const isData = (service: Service) => !service.build && DATA.has(imageName(service.image ?? ""));
/** Where the lines shown give a service neither, there is nothing to start, and a guess would start something else. */
const isGiven = (service: Service) => Boolean(service.build || service.image);
// Without the flag it writes each folder as a path on the visitor's machine, and the project loses its own.
const WRITTEN_OUT =
  "Run `docker compose config --no-path-resolution`, which writes such parts out, and paste what it prints.";

/** A path as Weft takes one: inside the repository, with no `.` or `..` in it; empty for the folder itself. */
function inside(path: string): string | undefined {
  const parts = path.split("/").filter((part, i) => part !== "." && !(part === "" && i > 0));
  const bad = path.startsWith("/") || path.length > 250 || /[\\:$\n\t]/.test(path);
  return bad || parts.some((part) => part === ".." || part === ".git") ? undefined : parts.join("/");
}

const either = (items: readonly (string | number)[]) =>
  items.length < 2 ? String(items[0] ?? "") : `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`;

/** The project each app becomes: the service's own name, after the app's where one is given. */
function projectNames(apps: Service[], app: string | undefined): Map<string, string> {
  const taken = new Set<string>();
  return new Map(
    apps.map((service) => {
      const own = apps.length === 1 && app ? app : [app, service.name].filter(Boolean).join("-");
      const name = projectName(own) ?? "app";
      let free = name;
      for (let n = 2; taken.has(free); n += 1) free = projectName(`${name.slice(0, 26)}-${n}`)!;
      taken.add(free);
      return [service.name, free];
    }),
  );
}

/** The file's apps as they are reached. Between containers no port need be opened, so one whose port the file never
 *  names, and another's variable does (`http://api:3000`), listens on that. */
function reached(apps: Service[]): Service[] {
  const named = new Map(apps.map((service) => [service.name, service]));
  const calls = apps.flatMap((service) =>
    [...service.environment].flatMap(([key, value]) => hosts(key, value ?? "", named)),
  );
  return apps.map((service) => {
    const call = calls.find((host) => host.service === service.name && (host.port || host.scheme === "http"));
    if (service.ports.length > 0 || !call) return service;
    return { ...service, ports: [call.port ?? 80], inside: true };
  });
}

/** The lines that make an image start as the compose file starts it. */
function starting(service: Service): string[] {
  const exec = (words: string[]) => `[${words.map((word) => JSON.stringify(word.replaceAll("$$", "$"))).join(", ")}]`;
  const lines = service.ports.slice(0, 1).map((port) => `EXPOSE ${port}`);
  if (service.entrypoint) lines.push(`ENTRYPOINT ${exec(service.entrypoint)}`);
  // An ENTRYPOINT of Compose's own drops the image's CMD, where one further down a Dockerfile would keep it.
  if (service.command || service.entrypoint) lines.push(`CMD ${exec(service.command ?? [])}`);
  return lines;
}

/** One app as a project: what to commit, how it is made, and what to look at. */
function app(
  service: Service,
  project: string,
  repo: string,
): { file?: NewFile | undefined; create: string; notes: string[] } {
  const notes: string[] = [];
  const context = service.build && inside(service.build.context);
  const root = context || "";
  if (service.build && context === undefined) {
    notes.push(`It is built from \`${service.build.context}\`, outside this repository: name the one it is in.`);
  }
  const named = service.build?.dockerfile && inside(service.build.dockerfile);
  if (service.build?.dockerfile && !named) {
    notes.push(`Its Dockerfile, \`${service.build.dockerfile}\`, is outside the folder it is built from: move it in.`);
  }
  const theirs = named || "Dockerfile";
  const starts = starting(service);
  let file: NewFile | undefined;
  let dockerfile = named || undefined;
  if (!service.build) {
    file = { path: `Dockerfile.${project}`, lines: [`FROM ${service.image}`, ...starts].join("\n") };
    dockerfile = file.path;
  } else if (service.command || service.entrypoint) {
    dockerfile = `${theirs}.${project}`;
    const at = (path: string) => (root ? `${root}/${path}` : path);
    file = { path: at(dockerfile), copyOf: at(theirs), lines: starts.join("\n") };
  } else if (service.ports.length > 0) {
    notes.push(
      `Its Dockerfile has to say \`EXPOSE ${service.ports[0]}\`: Weft sends requests to the lowest port it names.`,
    );
  }
  if (service.build?.target) {
    notes.push(`The file builds the stage \`${service.build.target}\`. Weft builds a Dockerfile's last stage.`);
  }
  if (service.ports.length > 1) {
    notes.push(`It opens ${either(service.ports)}. Weft sends requests to one port, the lowest its image exposes.`);
  }
  if ([service.image ?? "", ...(service.command ?? []), ...(service.entrypoint ?? [])].some(filledIn)) {
    notes.push("Its image or command has a `$` that Compose fills in from your machine: write the value in.");
  }
  if (PROXIES.has(imageName(service.image ?? ""))) {
    notes.push("Weft's router already answers HTTPS with certificates of its own, so you may not need this one.");
  }
  const create = [
    `weft projects create ${project} --repo ${repo}`,
    ...(root ? [`--root-directory ${shellQuote(root)}`] : []),
    ...(dockerfile ? [`--dockerfile ${shellQuote(dockerfile)}`] : []),
  ].join(" ");
  return { file, create, notes };
}

/** What the file says that no project carries, each said once, with the services it is said of. */
function leftBehind(file: ComposeFile, apps: Service[], skipped: string[]): string[] {
  const named = (has: (service: Service) => boolean) => either(apps.filter(has).map((service) => service.name));
  const out: string[] = [];
  if (file.aliases.length > 0) {
    out.push(
      `Line ${file.aliases.slice(0, 10).join(", ")}: a part of the file repeated with \`*\`, which this page does not ` +
        `read. ${WRITTEN_OUT}`,
    );
  }
  const extended = either(file.services.filter(({ rest }) => rest.includes("extends")).map(({ name }) => name));
  if (extended) out.push(`\`extends\` (${extended}): this page does not read what it brings in. ${WRITTEN_OUT}`);
  const volumes = named((service) => service.volumes);
  if (volumes) {
    out.push(`Volumes (${volumes}): Weft mounts none, and what an app writes to its disk is gone at its next deploy.`);
  }
  const files = either(
    [...new Set(apps.flatMap((service) => service.envFiles))].slice(0, 10).map((file) => `\`${file}\``),
  );
  if (files)
    out.push(
      `The variables in ${files}: the \`.env\` checker beside this page makes commands of its own from that file.`,
    );
  const checks = named((service) => service.healthcheck);
  if (checks) {
    out.push(
      `Healthchecks (${checks}): a deploy goes live once the app listens on its port, and Weft asks production from ` +
        "outside once a minute.",
    );
  }
  for (const service of apps) {
    const rest = service.rest.filter((key) => key !== "extends").map((key) => `\`${key}\``);
    if (rest.length > 0) out.push(`${service.name}: ${either(rest)}, which Weft has no setting for.`);
  }
  out.push(...skipped);
  if (apps.length > 1) out.push("The order they start in: each app has to try again until what it calls answers.");
  return out;
}

/** What `file` is on Weft. `asked.name` goes before each project's name; `asked.repo` is the visitor's repository. */
export function convertCompose(file: ComposeFile, wanted: { name?: string; repo?: string } = {}): Conversion {
  const repo = repository(wanted.repo ?? "") ?? REPO_PLACEHOLDER;
  const apps = reached(file.services.filter((service) => isGiven(service) && !isData(service)));
  const prefix = projectName(wanted.name ?? "") ?? projectName(file.name ?? "");
  const names = projectNames(apps, prefix);
  const became = new Map<string, Became>(
    file.services.map((service) => {
      const project = names.get(service.name);
      return [service.name, project ? { project } : { data: true }];
    }),
  );
  const made: Row[] = [];
  const files: NewFile[] = [];
  const [creates, setups, sets, asks, deploys]: string[][] = [[], [], [], [], []];
  const asked: Asked[] = [];
  const skipped: string[] = [];
  const linked = new Set<string>();

  for (const held of file.services) {
    const project = names.get(held.name);
    const service = apps.find((app) => app.name === held.name);
    if (!project || !service) {
      const becomes = isGiven(held)
        ? "Stays where it is. Weft runs no databases, caches or queues today."
        : `Nothing yet: the file gives it no \`build\` and no \`image\` here. ${WRITTEN_OUT}`;
      made.push({ service: held.name, becomes, notes: [] });
      continue;
    }
    const { file: added, create, notes } = app(service, project, repo);
    if (added) files.push(added);
    creates!.push(create);
    let becomes = `The project ${project}, at an address of its own.`;
    if (service.ports.length === 0) {
      becomes = `The project ${project}, a background worker: the file gives it no port.`;
      setups!.push(`weft projects update ${project} --worker-only on`);
    } else if (service.inside) {
      becomes = `The project ${project}, with no public address: the file opens it inside the machine alone.`;
      notes.push(`To give it a public address, leave out \`weft access private ${project} on\`.`);
      setups!.push(`weft access private ${project} on`);
    }
    for (const [key, given] of new Map([...(service.build?.args ?? []), ...service.environment])) {
      const settled = settle(key, given, became);
      if (settled.how === "skip") {
        skipped.push(`\`${key}\` for ${service.name}: ${settled.why}.`);
        continue;
      }
      if (settled.calls && settled.calls !== service.name) {
        linked.add(project);
        linked.add(names.get(settled.calls)!);
      }
      if (settled.how === "set") sets!.push(`weft env set ${project} ${key} ${shellQuote(settled.value)}`);
      else {
        asks!.push(`weft env set ${project} ${key}`);
        asked.push({ project, name: key, why: settled.why });
      }
    }
    deploys!.push(`weft deploy ${project}`);
    made.push({ service: service.name, project, becomes, notes });
  }
  if (linked.size > 0) {
    const joined = [...names.values()].filter((name) => linked.has(name));
    const network = prefix ?? projectName(`${joined[0]!.slice(0, 26)}-net`)!;
    setups!.push(`weft networks create ${network}`, `weft networks add ${network} ${joined.join(" ")}`);
  }
  return {
    rows: made,
    files,
    commands: inOnePaste([creates, setups, sets, asks, deploys].flat() as string[]),
    asked,
    left: leftBehind(file, apps, skipped.slice(0, 40)),
    projects: apps.length,
  };
}
