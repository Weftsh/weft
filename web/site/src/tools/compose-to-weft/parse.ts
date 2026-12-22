// Minimal docker-compose.yml subset parser for the converter. Handles the common Compose v2/v3
// shapes people paste (services, ports, environment, healthcheck, volumes, depends_on). Not a
// full YAML 1.1 implementation — exotic anchors and merge keys are refused with a clear note.

export interface ComposeHealthcheck {
  test?: string;
  interval?: string;
  timeout?: string;
  retries?: number;
}

export interface ComposeService {
  name: string;
  image?: string;
  build?: string;
  command?: string;
  ports: string[];
  expose: string[];
  environment: Record<string, string>;
  volumes: string[];
  depends_on: string[];
  healthcheck?: ComposeHealthcheck;
  restart?: string;
}

export interface ComposeFile {
  services: ComposeService[];
  warnings: string[];
}

function stripComment(line: string): string {
  let inSingle = false;
  let inDouble = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i]!;
    if (ch === "'" && !inDouble) inSingle = !inSingle;
    else if (ch === '"' && !inSingle) inDouble = !inDouble;
    else if (ch === "#" && !inSingle && !inDouble) return line.slice(0, i).trimEnd();
  }
  return line;
}

function indentOf(line: string): number {
  const match = /^( *)/.exec(line);
  return match ? match[1]!.length : 0;
}

function unquote(value: string): string {
  const trimmed = value.trim();
  if ((trimmed.startsWith('"') && trimmed.endsWith('"')) || (trimmed.startsWith("'") && trimmed.endsWith("'"))) {
    return trimmed.slice(1, -1);
  }
  return trimmed;
}

function parseScalar(raw: string): string {
  return unquote(raw.trim());
}

function parseFlowList(raw: string): string[] {
  const inner = raw.trim().replace(/^\[/, "").replace(/\]$/, "");
  if (!inner.trim()) return [];
  return inner.split(",").map((part) => parseScalar(part));
}

type Block = { key: string; indent: number; value: string; children: Block[] };

function parseBlocks(lines: string[]): Block[] {
  const root: Block[] = [];
  const stack: { indent: number; children: Block[] }[] = [{ indent: -1, children: root }];

  for (const original of lines) {
    const line = stripComment(original);
    if (!line.trim()) continue;
    const indent = indentOf(line);
    const trimmed = line.trim();
    if (trimmed === "---" || trimmed.startsWith("%")) continue;

    while (stack.length > 1 && indent <= stack[stack.length - 1]!.indent) {
      stack.pop();
    }
    const parent = stack[stack.length - 1]!;

    if (trimmed.startsWith("- ")) {
      const item = trimmed.slice(2);
      // Mapping list items look like `- KEY: value`. Quoted scalars such as `- "8080:80"`
      // also contain a colon — keep those as plain list values.
      const mapping =
        !item.startsWith('"') && !item.startsWith("'") && !item.startsWith("[") && /^[A-Za-z_][\w.-]*\s*:/.test(item);
      if (mapping) {
        const colon = item.indexOf(":");
        const key = item.slice(0, colon).trim();
        const value = item.slice(colon + 1).trim();
        const block: Block = { key: `- ${key}`, indent, value, children: [] };
        parent.children.push(block);
        stack.push({ indent, children: block.children });
      } else {
        parent.children.push({ key: "-", indent, value: item, children: [] });
      }
      continue;
    }

    const colon = trimmed.indexOf(":");
    if (colon < 0) {
      parent.children.push({ key: trimmed, indent, value: "", children: [] });
      continue;
    }
    const key = trimmed.slice(0, colon).trim();
    const value = trimmed.slice(colon + 1).trim();
    const block: Block = { key, indent, value, children: [] };
    parent.children.push(block);
    stack.push({ indent, children: block.children });
  }
  return root;
}

function findChild(blocks: Block[], key: string): Block | undefined {
  return blocks.find((b) => b.key === key);
}

function listValues(block: Block | undefined): string[] {
  if (!block) return [];
  if (block.value.startsWith("[")) return parseFlowList(block.value);
  if (block.value && block.children.length === 0) return [parseScalar(block.value)];
  const out: string[] = [];
  for (const child of block.children) {
    if (child.key === "-") out.push(parseScalar(child.value));
    else if (child.key.startsWith("- ")) out.push(parseScalar(child.value || child.key.slice(2)));
  }
  return out;
}

function envMap(block: Block | undefined): Record<string, string> {
  const out: Record<string, string> = {};
  if (!block) return out;
  if (block.value.startsWith("[")) {
    for (const item of parseFlowList(block.value)) {
      const eq = item.indexOf("=");
      if (eq > 0) out[item.slice(0, eq)] = item.slice(eq + 1);
      else out[item] = "";
    }
    return out;
  }
  for (const child of block.children) {
    if (child.key === "-") {
      const item = parseScalar(child.value);
      const eq = item.indexOf("=");
      if (eq > 0) out[item.slice(0, eq)] = item.slice(eq + 1);
      else out[item] = "";
      continue;
    }
    if (child.key.startsWith("- ")) {
      const key = child.key.slice(2).trim();
      out[key] = parseScalar(child.value);
      continue;
    }
    out[child.key] = parseScalar(child.value);
  }
  return out;
}

function parseHealthcheck(block: Block | undefined): ComposeHealthcheck | undefined {
  if (!block) return undefined;
  const testBlock = findChild(block.children, "test");
  let test: string | undefined;
  if (testBlock) {
    if (testBlock.value.startsWith("[")) test = parseFlowList(testBlock.value).join(" ");
    else if (testBlock.value) test = parseScalar(testBlock.value);
    else test = listValues(testBlock).join(" ");
  }
  const interval = findChild(block.children, "interval")?.value;
  const timeout = findChild(block.children, "timeout")?.value;
  const retriesRaw = findChild(block.children, "retries")?.value;
  const retries = retriesRaw ? Number(retriesRaw) : undefined;
  return {
    test,
    interval: interval ? parseScalar(interval) : undefined,
    timeout: timeout ? parseScalar(timeout) : undefined,
    retries: Number.isFinite(retries) ? retries : undefined,
  };
}

function serviceFromBlock(name: string, block: Block): ComposeService {
  const image = findChild(block.children, "image")?.value;
  const buildBlock = findChild(block.children, "build");
  let build: string | undefined;
  if (buildBlock) {
    if (buildBlock.value) build = parseScalar(buildBlock.value);
    else {
      const context = findChild(buildBlock.children, "context")?.value;
      build = context ? parseScalar(context) : ".";
    }
  }
  const commandBlock = findChild(block.children, "command");
  let command: string | undefined;
  if (commandBlock) {
    if (commandBlock.value.startsWith("[")) command = parseFlowList(commandBlock.value).join(" ");
    else if (commandBlock.value) command = parseScalar(commandBlock.value);
    else command = listValues(commandBlock).join(" ");
  }
  const depends = findChild(block.children, "depends_on");
  let depends_on: string[] = [];
  if (depends) {
    if (depends.value.startsWith("[")) depends_on = parseFlowList(depends.value);
    else if (depends.children.some((c) => c.key === "-" || c.key.startsWith("- "))) {
      depends_on = listValues(depends);
    } else {
      depends_on = depends.children.map((c) => c.key);
    }
  }
  return {
    name,
    image: image ? parseScalar(image) : undefined,
    build,
    command,
    ports: listValues(findChild(block.children, "ports")),
    expose: listValues(findChild(block.children, "expose")),
    environment: envMap(findChild(block.children, "environment")),
    volumes: listValues(findChild(block.children, "volumes")),
    depends_on,
    healthcheck: parseHealthcheck(findChild(block.children, "healthcheck")),
    restart: findChild(block.children, "restart")?.value
      ? parseScalar(findChild(block.children, "restart")!.value)
      : undefined,
  };
}

/** Parse a docker-compose.yml string into services and warnings. */
export function parseCompose(text: string): ComposeFile {
  const warnings: string[] = [];
  if (/^\s*&\w+/m.test(text) || /\*\w+/.test(text) || /<<\s*:/.test(text)) {
    warnings.push("YAML anchors, aliases or merge keys were ignored — paste an expanded compose file.");
  }
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const blocks = parseBlocks(lines);
  const servicesBlock = findChild(blocks, "services");
  if (!servicesBlock) {
    return { services: [], warnings: ["No services: block found."] };
  }
  const services: ComposeService[] = [];
  for (const child of servicesBlock.children) {
    if (child.key === "-" || child.key.startsWith("- ")) continue;
    services.push(serviceFromBlock(child.key, child));
  }
  if (services.length === 0) warnings.push("services: was empty.");
  return { services, warnings };
}
