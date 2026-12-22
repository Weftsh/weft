import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { harmless, looksSecret, projectName, refusedVariable, repository, shellQuote } from "./commands.ts";
import { MOST_PASTED, tooMuch } from "./pasted.ts";

/** Each is a secret, or holds one, and a list of names for secrets has missed most of them. */
const NAMED_NOTHING_LIKE_A_SECRET = [
  ["SMTP_PASS", "s3cret"],
  ["DB_PASS", "s3cret"],
  ["MYSQL_PWD", "s3cret"],
  ["REDIS_AUTH", "s3cret"],
  ["BASIC_AUTH", "admin:s3cret"],
  ["AUTHORIZATION", "Bearer s3cret"],
  ["SLACK_WEBHOOK_URL", "https://hooks.example.com/services/T0/B0/s3cret"],
  ["DATABASE_CONNECTION", "Server=db;Uid=sa;Pwd=s3cret"],
  ["LICENCE", "s3cret"],
  ["CALLBACK", "https://example.com/?code=s3cret"],
  ["HOOK", "http://api:3000/hooks/s3cret9"],
  ["OPS", "http://s3cret@api:3000"],
  ["PIN", "12345678"],
];

describe("what a command is given", () => {
  it("quotes a value so a shell reads it back whole", () => {
    assert.equal(shellQuote("postgres-16.example:5432/app"), "postgres-16.example:5432/app");
    assert.equal(shellQuote(""), "''");
    assert.equal(shellQuote("a b"), "'a b'");
    assert.equal(shellQuote("it's $(id) `id` ; touch x"), "'it'\\''s $(id) `id` ; touch x'");
    assert.equal(shellQuote("two\nlines"), "'two\nlines'");
  });

  it("makes a project's name from any text, as the control plane takes one", () => {
    assert.equal(projectName("Web_App"), "web-app");
    assert.equal(projectName("  --shop--api-- "), "shop-api");
    assert.equal(projectName("2fa"), "app-2fa");
    assert.equal(projectName("été"), "t");
    assert.equal(projectName("..."), undefined);
    const long = projectName(`${"a".repeat(29)}-${"b".repeat(9)}`);
    assert.equal(long, "a".repeat(29), "cut at 30, with no hyphen left at its end");
  });

  it("reads a repository from its name or its address, and nothing else", () => {
    for (const text of ["acme/shop", " https://github.com/acme/shop.git ", "git@github.com:acme/shop.git"]) {
      assert.equal(repository(text), "acme/shop", text);
    }
    for (const text of ["", "acme", "acme/shop/tree/main", "acme/shop; id", "-acme/shop", "acme/..", "a_b/shop"]) {
      assert.equal(repository(text), undefined, text);
    }
  });

  it("knows the variables Weft refuses", () => {
    for (const name of ["PORT", "WEFT_TOKEN", "9LIVES", "MY-VAR", "", "A".repeat(257)]) {
      assert.ok(refusedVariable(name), name);
    }
    for (const name of ["PORTAL", "_x", "DATABASE_URL"]) assert.equal(refusedVariable(name), undefined, name);
  });

  it("takes a value for a secret by its name, or by the password in it", () => {
    for (const [name, value] of [
      ["STRIPE_SECRET_KEY", "x"],
      ["DB_PASSWORD", "x"],
      ["GITHUB_TOKEN", "x"],
      ["SENTRY_DSN", "x"],
      ["DATABASE_URL", "postgres://app:secret@db.example/app"],
    ]) {
      assert.ok(looksSecret(name!, value!), name);
    }
    for (const [name, value] of [
      ["NODE_ENV", "production"],
      ["API_URL", "https://api.example.com:8443/v1"],
      ["MAIL_FROM", "shop@example.com"],
    ]) {
      assert.ok(!looksSecret(name!, value!), name);
    }
  });

  it("takes a value for harmless only where it knows it to be, whatever its name says", () => {
    for (const [name, value] of [
      ["NODE_ENV", "production"],
      ["LOG_LEVEL", "info"],
      ["DEBUG", "false"],
      ["WORKERS", "4"],
      ["API_URL", "https://api.example.com:8443"],
      ["SELF", "http://api:3000/v1/login"],
    ]) {
      assert.ok(harmless(name!, value!), name);
    }
    for (const [name, value] of NAMED_NOTHING_LIKE_A_SECRET) assert.ok(!harmless(name!, value!), name);
    assert.ok(!harmless("DB_PASS", "123456"), "a name that says it is a secret is believed");
  });
});

describe("how much of a paste is read", () => {
  it("turns away what no file of its kind reaches, before reading it", () => {
    assert.equal(tooMuch("a: 1\n".repeat(1_000), "files"), undefined);
    assert.equal(
      tooMuch("a".repeat(5 * 1_048_576), "compose files"),
      "That is more than this page reads: compose files of up to 256 KB.",
    );
    assert.match(tooMuch("\n".repeat(MOST_PASTED), "files") ?? "", /262,145 lines/);
  });
});
