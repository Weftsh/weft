import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { inAShell } from "../common/in-a-shell.ts";
import { checkEnv, ENV_EXAMPLE, type Checked } from "./lint.ts";
import { readEnv } from "./read.ts";

function check(text: string, project = "shop"): Checked {
  const checked = checkEnv(text, project);
  assert.ok(!("refused" in checked));
  return checked;
}
/** What is said of `name`, all of it. */
const of = (checked: Checked, name: string) =>
  checked.findings
    .filter((finding) => finding.name === name)
    .map(({ words }) => words)
    .join(" ");

/** A key's shape, put together here so that no scan of this repository takes it for one. */
const GITHUB = `${["gh", "p_"].join("")}${"a1".repeat(18)}`;

describe("readEnv", () => {
  it("reads names, quotes, comments and values that run over lines, as dotenv does", () => {
    const { variables, unread } = readEnv(`# a comment
A=1
export B="two words" # said "so"
C='it''s'
KEY="-----BEGIN
middle
-----END"
D = spaced
no equals sign
=nothing
E=a=b
`);
    const got = variables.map(({ line, name, value, open }) => [line, name, value, open]);
    assert.deepEqual(got, [
      [2, "A", "1", false],
      [3, "B", "two words", false],
      [4, "C", "'it''s'", true],
      [5, "KEY", "-----BEGIN\nmiddle\n-----END", false],
      [8, "D", "spaced", false],
      [11, "E", "a=b", false],
    ]);
    assert.deepEqual(unread, [9, 10]);
  });

  it("reads on after a quote that never closes, in the time the file takes", () => {
    const from = process.cpuUsage();
    for (const line of ['A="x\n', "A='x\n", "A=`\n", 'A="\\"\n', 'A="b" c\n', "= \n", "export \n", "A=\\\\\\\n"]) {
      const text = line.repeat(Math.floor(250_000 / line.length));
      assert.ok(readEnv(text).variables.length + readEnv(text).unread.length > 0, line);
    }
    const { user, system } = process.cpuUsage(from);
    const worked = (user + system) / 1_000;
    assert.ok(worked < 3_000, `${worked} ms of work`);
  });
});

describe("the commands a .env file becomes", () => {
  const file = `NODE_ENV=production
PORT=3000
export DATABASE_URL=postgres://shop:hunter2@db.example:5432/shop?a=1&b=2
MAIL_FROM="Shop <orders@shop.example>" # who it is from
GREETING='$(id) \`id\` & "hi"; # all of it'
WITH_EQUALS=a=b==
PHRASE=two words
DASH=--json
`;

  it("give each variable the value the file has, whatever is in it, and deploy once", () => {
    const { commands, asked, set } = check(file);
    assert.deepEqual(asked, []);
    assert.equal(set, 7);
    const { calls } = inAShell(commands, { ".env": file });
    const given = calls.map(({ words, stdin }) => [words[3], stdin?.replace(/\n$/, "")]);
    assert.deepEqual(given, [
      ["NODE_ENV", "production"],
      ["DATABASE_URL", "postgres://shop:hunter2@db.example:5432/shop?a=1&b=2"],
      ["MAIL_FROM", "Shop <orders@shop.example>"],
      ["GREETING", '$(id) `id` & "hi"; # all of it'],
      ["WITH_EQUALS", "a=b=="],
      ["PHRASE", "two words"],
      ["DASH", "--json"],
    ]);
    assert.deepEqual(
      calls.map(({ words }) => words.slice(4)),
      [...Array.from({ length: 6 }, () => ["--no-redeploy"]), []],
      "every command but the last leaves what runs as it is",
    );
  });

  it("read a file whose lines end as Windows ends them", () => {
    const { commands } = check('A="x y"\nB=z\n');
    const { calls } = inAShell(commands, { ".env": 'A="x y"\r\nB=z\r\n' });
    assert.deepEqual(
      calls.map(({ stdin }) => stdin),
      ["x y\n", "z\r\n"],
      "the CLI takes the line's end off",
    );
  });

  it("hold no value the page was given, secret or not", () => {
    const { commands } = check(file + ENV_EXAMPLE);
    for (const value of ["hunter2", "production", "keyboard-cat", "replace_me", "two words", "orders@"]) {
      assert.ok(!commands.includes(value), value);
    }
  });

  it("never set PORT, a name of Weft's own, a name no variable has or an empty one, and say why", () => {
    const checked = check('PORT=3000\nWEFT_TOKEN=x\nMY-VAR=1\n2FA=1\nEMPTY=\nQUOTED=""\nCOLOR=#fff\nOK=1\n');
    assert.equal(checked.commands, "sed -n 's/^OK=//p' .env | weft env set shop OK");
    assert.equal(checked.left, 7);
    assert.match(of(checked, "PORT"), /^Left out: Weft sets it itself/);
    assert.match(of(checked, "COLOR"), /reads as a comment/);
    for (const name of ["WEFT_TOKEN", "MY-VAR", "2FA", "EMPTY", "QUOTED"])
      assert.match(of(checked, name), /^Left out: /);
    assert.equal(check("PORT=3000\n").commands, "", "and with nothing to set there is nothing to run");
  });

  it("ask for a value that programs do not all read alike, and say why", () => {
    const text = `TWICE=1
TWICE=2
KEY="-----BEGIN
-----END"
BREAKS="a\\nb"
HASH=abc#def
SPACED = 1
MADE=\${TWICE}/x
OPEN="abc
`;
    const { asked, commands } = check(text);
    const names = asked.map(({ name }) => name);
    assert.deepEqual(names, ["TWICE", "KEY", "BREAKS", "HASH", "SPACED", "MADE", "OPEN"]);
    assert.doesNotMatch(commands, /sed/);
    const [first] = inAShell(commands, {}, "typed by hand\n").calls;
    assert.deepEqual(first, { words: ["env", "set", "shop", "TWICE", "--no-redeploy"], stdin: "typed by hand\n" });
  });

  it("name the project as Weft names one, and stand something in until it is given", () => {
    assert.match(check("A=1", "My Shop").commands, /weft env set my-shop A$/);
    assert.match(check("A=1", "; touch made").commands, /weft env set touch-made A$/);
    assert.match(check("A=1", "").commands, /weft env set my-app A$/);
  });
});

describe("what is said of a .env file", () => {
  it("finds a secret too short to keep one, and a placeholder left in", () => {
    const checked = check(
      `SESSION_SECRET=keyboard-cat\nJWT_SECRET=${"0f".repeat(16)}\nAPP_PASSWORD=changeme\nMODE=test\n`,
    );
    assert.match(of(checked, "SESSION_SECRET"), /^It is 12 characters long/);
    assert.equal(of(checked, "JWT_SECRET"), "");
    assert.match(of(checked, "APP_PASSWORD"), /placeholder/);
    assert.equal(of(checked, "MODE"), "", "a word is a placeholder only where a secret stands");
  });

  it("finds an address no server can reach", () => {
    const checked = check(`A=postgres://u:p@localhost:5432/x
B=http://127.0.0.1:3000
C=redis://cache:6379
D=https://api.example.com/localhost
E=http://api.internal
`);
    assert.match(of(checked, "A"), /`localhost` is whatever machine the app runs on/);
    assert.match(of(checked, "B"), /`127\.0\.0\.1`/);
    assert.match(of(checked, "C"), /`cache` is a name only your own network knows/);
    assert.equal(of(checked, "D") + of(checked, "E"), "");
  });

  it("finds a secret whose name puts it in the page, and leaves a key meant for one", () => {
    const checked = check("NEXT_PUBLIC_API_SECRET=abcdef0123456789\nVITE_MAPS_KEY=abcdef0123456789\n");
    assert.match(of(checked, "NEXT_PUBLIC_API_SECRET"), /every visitor would get it/);
    assert.equal(of(checked, "VITE_MAPS_KEY"), "");
  });

  it("names the kind of a key it knows, never the key, and how to see whether git has it", () => {
    // Each is put together here, so that none reads as a key to what looks for keys in this repository.
    const known = [
      ["a GitHub token", GITHUB],
      ["an AWS access key ID", `AKIA${"0".repeat(16)}`],
      ["a live Stripe key", `sk_live_${"0".repeat(24)}`],
      ["a private key", `-----${"BEGIN"} PRIVATE ${"KEY"}-----`],
      ["a private key", `-----${"BEGIN"} RSA PRIVATE ${"KEY"}-----`],
    ] as const;
    for (const [kind, key] of known) {
      const said = check(`A="${key}"\n`)
        .findings.map(({ words }) => words)
        .join();
      assert.ok(said.includes(`${kind}. \`git log --all --oneline -- .env\``), `${kind}: ${said}`);
      assert.ok(!said.includes(key));
    }
  });

  it("has nothing to say of a file with nothing wrong", () => {
    const checked = check(
      `NODE_ENV=production\nSESSION_SECRET=${"0123456789abcdef".repeat(4)}\nURL=https://example.com\n`,
    );
    assert.deepEqual(checked.findings, []);
    assert.equal(checked.set, 3);
  });

  it("turns away a paste no .env file reaches", () => {
    assert.ok("refused" in checkEnv("A=1\n".repeat(1_500_000)));
  });
});
