// What a compose file says of each service that matters to moving it, in the words Compose reads it by
// (https://docs.docker.com/reference/compose-file/services/).

import { tooMuch } from "../common/pasted.ts";
import { readYaml, YamlError, type Yaml } from "./yaml.ts";

export interface Build {
  /** The folder it is built from, relative to the compose file. */
  context: string;
  /** Its Dockerfile, relative to that folder, when the file names one. */
  dockerfile?: string | undefined;
  target?: string | undefined;
  args: Map<string, string | null>;
}

export interface Service {
  name: string;
  image?: string | undefined;
  build?: Build | undefined;
  /** As Compose runs it: a list as it stands, text split into words, never a shell. */
  command?: string[] | undefined;
  entrypoint?: string[] | undefined;
  /** The TCP ports the container listens on, in the file's order. */
  ports: number[];
  /** Nothing outside the machine reached it: `expose` alone, or `ports` on 127.0.0.1. */
  inside: boolean;
  /** A value the file leaves to the machine it runs on (`KEY:`, `- KEY`) is none. */
  environment: Map<string, string | null>;
  envFiles: string[];
  volumes: boolean;
  healthcheck: boolean;
  /** Keys Weft has nothing for, as the file writes them. */
  rest: string[];
}

export interface ComposeFile {
  /** The file's own `name:`, or none. */
  name?: string | undefined;
  services: Service[];
  /** Lines that repeat another part of the file, whose values are not read. */
  aliases: number[];
}

/** A file this page cannot read, and why, in words for the visitor. */
export class ComposeError extends Error {}

/** More than any one machine's compose file, and few enough to draw. */
export const MOST_SERVICES = 40;

/** Read here, or true of every project on Weft with nothing to say about it. */
const KNOWN = new Set(
  (
    "image build command entrypoint ports expose environment env_file volumes healthcheck depends_on links networks " +
    "restart container_name hostname stdin_open tty init pull_policy platform labels logging attach stop_grace_period"
  ).split(" "),
);

const isMap = (value: Yaml | undefined): value is Map<string, Yaml> => value instanceof Map;
const text = (value: Yaml | undefined): string | undefined => (typeof value === "string" ? value : undefined);
const list = (value: Yaml | undefined): Yaml[] => (Array.isArray(value) ? value : value == null ? [] : [value]);
const texts = (value: Yaml | undefined): string[] => list(value).filter((item) => typeof item === "string");

/** `text` as Compose splits a command: on spaces, quotes and backslashes read as a shell reads them. */
export function words(line: string): string[] {
  const out: string[] = [];
  let word: string | undefined;
  let quote = "";
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i]!;
    if (quote) {
      if (ch === quote) quote = "";
      else word += ch === "\\" && quote === '"' && i + 1 < line.length ? line[(i += 1)]! : ch;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
      word ??= "";
    } else if (/\s/.test(ch)) {
      if (word !== undefined) out.push(word);
      word = undefined;
    } else word = (word ?? "") + (ch === "\\" && i + 1 < line.length ? line[(i += 1)]! : ch);
  }
  if (word !== undefined) out.push(word);
  return out;
}

function command(value: Yaml | undefined): string[] | undefined {
  const line = text(value);
  const read = line === undefined ? texts(value) : words(line);
  return read.length > 0 ? read : undefined;
}

/** `KEY: value` or `- KEY=value`, in the file's order. */
function variables(value: Yaml | undefined): Map<string, string | null> {
  if (isMap(value)) return new Map([...value].map(([key, held]) => [key, text(held) ?? null]));
  return new Map(
    texts(value).map((item) => {
      const at = item.indexOf("=");
      return at < 0 ? [item, null] : [item.slice(0, at), item.slice(at + 1)];
    }),
  );
}

/** The container's side of a port mapping, and whether the machine opened it to itself alone. */
function port(entry: Yaml): { number: number; loopback: boolean } | undefined {
  const mapping = text(entry) ?? (isMap(entry) ? text(entry.get("target")) : undefined);
  if (mapping === undefined) return undefined;
  const [address = "", protocol = isMap(entry) ? text(entry.get("protocol")) : undefined] = mapping.split("/");
  if (protocol && protocol !== "tcp") return undefined;
  const host = isMap(entry) ? (text(entry.get("host_ip")) ?? "") : address;
  const number = Number(address.slice(address.lastIndexOf(":") + 1).split("-")[0]);
  if (!Number.isInteger(number) || number < 1 || number > 65_535) return undefined;
  return { number, loopback: /^(127\.|localhost|\[?::1\]?)/.test(host) };
}

function build(value: Yaml | undefined): Build | undefined {
  if (typeof value === "string") return { context: value, args: new Map() };
  if (!isMap(value)) return undefined;
  return {
    context: text(value.get("context")) ?? ".",
    dockerfile: text(value.get("dockerfile")),
    target: text(value.get("target")),
    args: variables(value.get("args")),
  };
}

function service(name: string, block: Map<string, Yaml>): Service {
  const ports = list(block.get("ports")).flatMap((entry) => port(entry) ?? []);
  const exposed = list(block.get("expose")).flatMap((entry) => port(entry) ?? []);
  const numbers = [...new Set([...ports, ...exposed].map((held) => held.number))];
  return {
    name,
    image: text(block.get("image")),
    build: build(block.get("build")),
    command: command(block.get("command")),
    entrypoint: command(block.get("entrypoint")),
    ports: numbers,
    inside: numbers.length > 0 && ports.every((held) => held.loopback),
    environment: variables(block.get("environment")),
    envFiles: list(block.get("env_file")).flatMap((file) => text(isMap(file) ? file.get("path") : file) ?? []),
    volumes: list(block.get("volumes")).length > 0,
    healthcheck: isMap(block.get("healthcheck")),
    rest: [...block.keys()].filter((key) => !KNOWN.has(key) && !key.startsWith("x-")).slice(0, 20),
  };
}

/** Reads a compose file, or throws a [`ComposeError`] that says what stopped it. */
export function parseCompose(source: string): ComposeFile {
  const refused = tooMuch(source, "compose files");
  if (refused) throw new ComposeError(refused);
  if (!source.trim()) throw new ComposeError("Paste a compose file, or pick an example.");
  let read;
  try {
    read = readYaml(source);
  } catch (error) {
    if (error instanceof YamlError) throw new ComposeError(`Line ${error.line} ${error.message}.`);
    throw error;
  }
  const services = isMap(read.value) ? read.value.get("services") : undefined;
  if (!isMap(services)) throw new ComposeError("There is no services: in this file, and that is what Weft would run.");
  const named = [...services].flatMap(([name, block]) => (isMap(block) ? [service(name, block)] : []));
  if (named.length === 0) throw new ComposeError("services: is empty.");
  if (named.length > MOST_SERVICES) {
    throw new ComposeError(`This file has ${named.length} services. This page reads ${MOST_SERVICES} at most.`);
  }
  return {
    name: isMap(read.value) ? text(read.value.get("name")) : undefined,
    services: named,
    aliases: [...new Set(read.aliases)],
  };
}
