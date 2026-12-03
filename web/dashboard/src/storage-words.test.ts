import assert from "node:assert/strict";
import { test } from "node:test";

import { connected, kept, place } from "./storage-words.ts";

const bucket = {
  endpoint: "https://s3.eu-central-1.amazonaws.com",
  region: "eu-central-1",
  bucket: "acme-weft",
  prefix: "weft",
  access_key_id: "AKIAWEFT",
  connected_at: 1,
};

test("says where builds are kept as the CLI does", () => {
  assert.equal(place(bucket), "acme-weft/weft/");
  assert.equal(place({ ...bucket, prefix: "" }), "acme-weft (the whole bucket)");
  assert.match(connected(bucket), /^Connected acme-weft\/weft\/: writing, reading and deleting all worked\./);
  assert.match(kept(bucket), /^Servers keep their builds in acme-weft\/weft\//);
});

test("says builds stay on each server while there is no bucket", () => {
  assert.match(kept(null), /^Builds stay on the server that made them/);
  assert.match(kept(undefined), /^Builds stay on the server that made them/);
});
