import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { inAShell } from "../common/in-a-shell.ts";
import { convertCompose, type Conversion } from "./convert.ts";
import { COMPOSE_EXAMPLES } from "./examples.ts";
import { ComposeError, parseCompose, words } from "./parse.ts";

const convert = (text: string, wanted?: { name?: string; repo?: string }) => convertCompose(parseCompose(text), wanted);
const lines = (made: Conversion) => made.commands.split(" &&\n");
const row = (made: Conversion, service: string) => made.rows.find((held) => held.service === service);

function refused(text: string): string {
  try {
    parseCompose(text);
  } catch (error) {
    assert.ok(error instanceof ComposeError);
    return error.message;
  }
  return "";
}

describe("a compose file as Weft runs it", () => {
  it("makes a project of each app, runs a worker as one, and leaves the database where it is", () => {
    const made = convert(COMPOSE_EXAMPLES["node-api"]!, { repo: "acme/shop" });
    assert.deepEqual(lines(made), [
      "weft projects create api --repo acme/shop",
      "weft projects create worker --repo acme/shop --dockerfile Dockerfile.worker",
      "weft projects update worker --worker-only on",
      "weft networks create api-net",
      "weft networks add api-net api worker",
      "weft env set api NODE_ENV production",
      "weft env set worker API_URL http://api.internal",
      "weft env set api DATABASE_URL",
      "weft env set worker DATABASE_URL",
      "weft deploy api",
      "weft deploy worker",
    ]);
    assert.equal(made.projects, 2);
    assert.match(row(made, "db")!.becomes, /Stays where it is/);
    assert.match(row(made, "api")!.notes.join(), /EXPOSE 3000/);
  });

  it("uses the command the file names, never one of its own", () => {
    const made = convert(`services:
  app:
    build:
      context: ./server
      dockerfile: docker/prod.Dockerfile
    command: gunicorn "shop app:app" -b 0.0.0.0:8000
    ports: ["8000:8000"]
  jobs:
    build: ./server
    entrypoint: ["celery", "-A", "shop"]
`);
    assert.deepEqual(made.files, [
      {
        path: "server/docker/prod.Dockerfile.app",
        copyOf: "server/docker/prod.Dockerfile",
        lines: 'EXPOSE 8000\nCMD ["gunicorn", "shop app:app", "-b", "0.0.0.0:8000"]',
      },
      {
        path: "server/Dockerfile.jobs",
        copyOf: "server/Dockerfile",
        lines: 'ENTRYPOINT ["celery", "-A", "shop"]\nCMD []',
      },
    ]);
    assert.ok(
      lines(made).includes(
        "weft projects create app --repo owner/repo --root-directory server --dockerfile docker/prod.Dockerfile.app",
      ),
    );
    assert.doesNotMatch(JSON.stringify(made), /npm/);
  });

  it("runs an image from a Dockerfile that starts from it, on the port the file names", () => {
    const made = convert(COMPOSE_EXAMPLES["static-redis"]!);
    assert.deepEqual(made.files, [{ path: "Dockerfile.web", lines: "FROM nginx:alpine\nEXPOSE 80" }]);
    assert.deepEqual(lines(made), [
      "weft projects create web --repo owner/repo --dockerfile Dockerfile.web",
      "weft deploy web",
    ]);
  });

  it("never sets PORT, a name of Weft's own or an empty value, and says why of each", () => {
    const made = convert(`services:
  api:
    build: .
    ports: ["3000:3000"]
    environment:
      - PORT=3000
      - WEFT_TOKEN=x
      - EMPTY=
      - LOG_LEVEL=info
`);
    assert.deepEqual(
      lines(made).filter((line) => line.startsWith("weft env")),
      ["weft env set api LOG_LEVEL info"],
    );
    const left = made.left.join("\n");
    for (const name of ["PORT", "WEFT_TOKEN", "EMPTY"]) assert.match(left, new RegExp(`\`${name}\` for api: `));
  });

  it("puts no secret, and no value it does not know, on a command line", () => {
    const made = convert(`services:
  api:
    build: .
    environment:
      STRIPE_SECRET_KEY: sk-not-a-real-one
      DATABASE_URL: postgres://app:hunter2@db.example/app
      FROM_MACHINE:
      TAG: \${TAG:-x1y2}
      PRICE: $$5
`);
    assert.doesNotMatch(made.commands, /not-a-real-one|hunter2|x1y2/);
    assert.deepEqual(
      made.asked.map((ask) => ask.name),
      ["STRIPE_SECRET_KEY", "DATABASE_URL", "FROM_MACHINE", "TAG", "PRICE"],
    );
  });

  // Each of these was once printed with its value, as its name is on no list of names for secrets.
  it("asks for every value it does not know to be harmless, whatever its name", () => {
    const made = convert(`services:
  api:
    build: .
    environment:
      SMTP_PASS: s3cret
      DB_PASS: s3cret
      MYSQL_PWD: s3cret
      REDIS_AUTH: s3cret
      BASIC_AUTH: admin:s3cret
      AUTHORIZATION: Bearer s3cret
      SLACK_WEBHOOK_URL: https://hooks.example.com/services/T0/B0/s3cret
      DATABASE_CONNECTION: Server=db.example;Uid=sa;Pwd=s3cret
      LICENCE: s3cret
      HOOK: http://web:3000/hooks/s3cret9
      LOG_LEVEL: info
      WORKERS: 4
      AUTH_URL: http://web:3000/login
  web: { build: ./web, ports: ["3000:3000"] }
`);
    assert.doesNotMatch(made.commands, /s3cret/);
    assert.equal(made.asked.length, 10);
    assert.deepEqual(
      lines(made).filter((line) => /^weft env set api \S+ \S/.test(line)),
      [
        "weft env set api LOG_LEVEL info",
        "weft env set api WORKERS 4",
        "weft env set api AUTH_URL http://web.internal/login",
      ],
    );
  });

  it("makes nothing of a service whose build or image it was not given, and says how to get one", () => {
    const made = convert(`x-app: &app
  image: acme/app:1
services:
  web: { build: ., ports: ["3000:3000"] }
  worker: { extends: web, command: node worker.js }
  mail: { <<: *app, command: node mail.js }
  api: { build: ./api, extends: { file: common.yml, service: base }, environment: { JOBS: "http://worker:9000" } }
`);
    assert.doesNotMatch(JSON.stringify(made), /scratch/);
    assert.deepEqual(
      made.files.map((file) => file.path),
      [],
    );
    assert.deepEqual(
      lines(made).filter((line) => / (worker|mail)( |$)/.test(line)),
      [],
    );
    for (const service of ["worker", "mail"]) {
      assert.equal(row(made, service)!.project, undefined);
      assert.match(row(made, service)!.becomes, /`docker compose config --no-path-resolution`/);
    }
    assert.equal(made.projects, 2);
    assert.match(made.left.join("\n"), /^`extends` \(worker and api\)/m);
    assert.doesNotMatch(JSON.stringify(made), /compose config`/, "alone it writes each folder as one on this machine");
    assert.match(made.asked.find((ask) => ask.name === "JOBS")!.why, /worker, which stays behind/);
  });

  it("is one paste a shell reads whole, so a command that waits for a secret is given the secret", () => {
    // `weft env set` with no value reads standard input to its end: the rest of the paste, were it not read by then.
    const { commands } = convert(COMPOSE_EXAMPLES["node-api"]!);
    const { calls } = inAShell(commands, {}, "postgres://app@db.example/app\n");
    assert.equal(calls.length, commands.split("\n").length);
    const asked = calls.filter(({ stdin }) => stdin !== undefined);
    assert.equal(asked[0]?.stdin, "postgres://app@db.example/app\n");
    const loose = inAShell(commands.replaceAll(" &&\n", "\n")).calls;
    assert.match(loose.at(-1)?.stdin ?? "", /weft deploy/, "and the lines alone would lose the rest to the first");
  });

  it("keeps an app off the internet that the file kept inside its machine", () => {
    const made = convert(`name: Shop
services:
  web:
    build: .
    ports: ["80:3000"]
    environment:
      AUTH_URL: http://auth/login
      ADMIN: http://admin:9000/a,http://admin:9000/b
  auth: { build: ./auth, expose: [9999] }
  admin: { build: ./admin }
  panel: { image: acme/panel, ports: ["127.0.0.1:8080:80"] }
`);
    const all = lines(made);
    for (const service of ["auth", "admin", "panel"]) {
      assert.ok(all.includes(`weft access private shop-${service} on`), service);
      assert.match(row(made, service)!.becomes, /no public address/);
    }
    assert.ok(!all.includes("weft access private shop-web on"));
    assert.ok(all.includes("weft env set shop-web AUTH_URL http://shop-auth.internal/login"));
    assert.ok(all.includes("weft env set shop-web ADMIN http://shop-admin.internal/a,http://shop-admin.internal/b"));
    assert.ok(all.includes("weft networks add shop shop-web shop-auth shop-admin"));
    assert.ok(!all.some((line) => line.includes("--worker-only")), "one that is called over HTTP is no worker");
  });

  it("says in words what it cannot carry over", () => {
    const made = convert(`services:
  api:
    build: { context: ../api, target: dev }
    env_file: [.env, .env.local]
    volumes: ["./data:/data"]
    privileged: true
    mem_limit: 2g
    healthcheck: { test: ["CMD", "true"] }
  copy:
    <<: *api
    image: api:\${VERSION}
`);
    const left = made.left.join("\n");
    assert.match(left, /^Line 10: a part of the file repeated/m);
    assert.match(left, /Volumes \(api\)/);
    assert.match(left, /`\.env` and `\.env\.local`/);
    assert.match(left, /`privileged` and `mem_limit`/);
    assert.match(left, /Healthchecks \(api\)/);
    const notes = row(made, "api")!.notes.join("\n");
    assert.match(notes, /`\.\.\/api`, outside this repository/);
    assert.match(notes, /the stage `dev`/);
    assert.match(row(made, "copy")!.notes.join(), /`\$` that Compose fills in/);
    assert.doesNotMatch(made.commands, /\.\./, "no path the control plane would refuse");
  });

  it("gives each project a name of its own that Weft takes", () => {
    const made = convert(
      `services:\n  Web_App: { build: a }\n  web-app: { build: b }\n  9to5: { build: c }\n  ${"x".repeat(40)}: { build: d }\n`,
      { name: "My Shop" },
    );
    const names = made.rows.map((held) => held.project!);
    assert.deepEqual(names.slice(0, 3), ["my-shop-web-app", "my-shop-web-app-2", "my-shop-9to5"]);
    assert.equal(new Set(names).size, 4);
    for (const name of names) assert.match(name, /^(?=.{1,30}$)[a-z][a-z0-9]*(-[a-z0-9]+)*$/);
  });

  it("holds text from the file inside quotes in a command", () => {
    const made = convert(`services:
  api:
    build: "a b;touch made-1"
    environment: { X: "$(touch made-2)'; touch made-3 #", "Y$(touch made-4)": "1" }
`);
    const ran = inAShell(made.commands);
    assert.deepEqual(ran.calls[0]?.words.slice(-2), ["--root-directory", "a b;touch made-1"]);
    const set = ran.calls.filter(({ words }) => words[0] === "env").map(({ words }) => words);
    assert.deepEqual(set, [["env", "set", "api", "X"]], "a value like that is asked for, and a name like that refused");
    assert.deepEqual(ran.made, [], "nothing in a file is run");
  });
});

describe("a file it does not convert", () => {
  it("says what stopped it", () => {
    assert.match(refused(""), /Paste a compose file/);
    assert.match(refused("version: '3'\n"), /no services:/);
    assert.match(refused("services:\n"), /no services:|empty/);
    assert.equal(refused("services:\n  api:\n\tbuild: ."), "Line 3 is indented with a tab, which YAML refuses.");
    assert.match(refused("a".repeat(5 * 1_048_576)), /up to 256 KB/);
    const many = Array.from({ length: 41 }, (_, i) => `  s${i}: { image: a }`).join("\n");
    assert.match(refused(`services:\n${many}`), /41 services/);
  });

  it("splits a command as Compose does", () => {
    assert.deepEqual(words(`sh -c "echo \\"a b\\"" 'c d' e\\ f ""`), ["sh", "-c", 'echo "a b"', "c d", "e f", ""]);
  });
});
