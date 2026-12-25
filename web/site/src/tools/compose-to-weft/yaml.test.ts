import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { readYaml, YamlError, type Yaml } from "./yaml.ts";

/** Maps as plain objects, to compare. */
function plain(value: Yaml): unknown {
  if (value instanceof Map) return Object.fromEntries([...value].map(([key, held]) => [key, plain(held)]));
  return Array.isArray(value) ? value.map(plain) : value;
}
const read = (text: string) => plain(readYaml(text).value);

function refused(text: string): string {
  try {
    readYaml(text);
  } catch (error) {
    assert.ok(error instanceof YamlError);
    return `${error.line} ${error.message}`;
  }
  return "";
}

describe("readYaml", () => {
  it("reads maps, lists at either indent, and lists of maps", () => {
    const text = `services:
  web:
    ports:
    - "80:80"
    - 3000:3000/tcp
    - target: 90
      published: 8080
  worker:
    links:
      -
        a: 1
      - b
`;
    assert.deepEqual(read(text), {
      services: {
        web: { ports: ["80:80", "3000:3000/tcp", { target: "90", published: "8080" }] },
        worker: { links: [{ a: "1" }, "b"] },
      },
    });
  });

  it("reads quotes, comments, block text and brackets as YAML does", () => {
    const text = `A: "x # y"  # a comment
B: it's fine # another
C:
D: ""
E: 'it''s'
F: "say \\"hi\\"\\n"
G: |
  first
    second # kept
H: >-
  npm run
  worker
I: ["sh",
  "-c", "echo 'a, b'"]
J: { context: ./web, args: [X=1, "Y=2, 3"] }
`;
    assert.deepEqual(read(text), {
      A: "x # y",
      B: "it's fine",
      C: null,
      D: "",
      E: "it's",
      F: 'say "hi"\n',
      G: "first\n  second # kept",
      H: "npm run worker",
      I: ["sh", "-c", "echo 'a, b'"],
      J: { context: "./web", args: ["X=1", "Y=2, 3"] },
    });
  });

  it("names the lines that repeat another part of the file, and takes a glob or a cron for text", () => {
    const text = `x-base: &base
  restart: always
web:
  <<: *base
  schedule: "*/5 * * * *"
  env: *base
  files: src/*.ts
`;
    const { value, aliases } = readYaml(text);
    assert.deepEqual(aliases, [4, 6]);
    assert.deepEqual(plain(value), {
      "x-base": { restart: "always" },
      web: { schedule: "*/5 * * * *", env: null, files: "src/*.ts" },
    });
  });

  it("says which line it stopped at", () => {
    assert.equal(refused("a:\n\tb: 1"), "2 is indented with a tab, which YAML refuses");
    assert.equal(refused("a: 1\n  b: 2"), "2 is indented further than the lines beside it");
    assert.equal(refused("a: [1, 2"), "1 opens a bracket that never closes");
    assert.equal(refused("a: 1\njust text"), "2 is no `key: value`");
  });

  it("refuses a file nested to run it out of stack, in brackets, in maps and in dashes", () => {
    const deep = "is nested deeper than any compose file";
    assert.equal(refused(`a: ${"[".repeat(100_000)}${"]".repeat(100_000)}`), `1 ${deep}`);
    assert.match(refused(Array.from({ length: 700 }, (_, i) => `${" ".repeat(i)}a:`).join("\n")), new RegExp(deep));
    assert.equal(refused(`${"- ".repeat(100_000)}a`), `1 ${deep}`);
  });

  it("reads a hostile file in the time it takes to read it, whatever it repeats", () => {
    const from = process.cpuUsage();
    for (const text of ['  a: "', "  b: [\n", "  - 'b\n", ":", "a:", "'", "&", '["a', ",", " ", "\\", "://"]) {
      for (const before of ["services:\n", "a: ", 'a: "', "a: ["]) {
        refused(before + text.repeat(Math.floor(100_000 / text.length / (text.includes("\n") ? 8 : 1))));
      }
    }
    const { user, system } = process.cpuUsage(from);
    const worked = (user + system) / 1_000;
    assert.ok(worked < 3_000, `${worked} ms of work`);
  });

  it("keeps a key named like an object's own parts a key", () => {
    const { value } = readYaml("__proto__:\n  polluted: yes\nconstructor: 1\n");
    assert.ok(value instanceof Map && value.has("__proto__") && value.has("constructor"));
    assert.equal(({} as Record<string, unknown>).polluted, undefined);
  });
});
