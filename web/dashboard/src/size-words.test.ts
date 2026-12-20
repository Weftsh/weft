import assert from "node:assert/strict";
import { test } from "node:test";

import { accountSize, defaultSize, gigabytes, sizeLabel } from "./size-words.ts";

test("each provider's default size is the one Weft picks: 2 vCPUs and about 4 GB", () => {
  assert.equal(defaultSize("hetzner"), "cx22");
  assert.equal(defaultSize("digitalocean"), "s-2vcpu-4gb");
  assert.equal(defaultSize("vultr"), "vc2-2c-4gb");
  assert.equal(defaultSize("aws"), "");
});

test("a size reads with its vCPUs, memory, disk and monthly price, and the default is marked", () => {
  const cx32 = {
    size: "cx32",
    vcpus: 4,
    memory_mb: 8192,
    disk_gb: 80,
    price_cents: 899,
    currency: "EUR",
    default: false,
  };
  assert.equal(sizeLabel(cx32), "cx32 · €8.99 a month · 4 vCPUs · 8 GB · 80 GB disk");
  const small = {
    size: "s-2vcpu-4gb",
    vcpus: 2,
    memory_mb: 4096,
    disk_gb: 80,
    price_cents: 2400,
    currency: "USD",
    default: true,
  };
  assert.equal(sizeLabel(small), "s-2vcpu-4gb · $24.00 a month · 2 vCPUs · 4 GB · 80 GB disk (default)");
  const unpriced = { size: "cx22", vcpus: 1, memory_mb: 512, disk_gb: 20, default: false };
  assert.equal(sizeLabel(unpriced), "cx22 · 1 vCPU · 0.5 GB · 20 GB disk");
  assert.equal(gigabytes(1024), "1 GB");
});

test("an account's size is the one it has, or its provider's default when the API did not say", () => {
  assert.equal(accountSize({ provider: "digitalocean", size: "s-4vcpu-8gb" }), "s-4vcpu-8gb");
  assert.equal(accountSize({ provider: "digitalocean" }), "s-2vcpu-4gb");
  assert.equal(accountSize({ provider: "vultr", size: "" }), "vc2-2c-4gb");
});
