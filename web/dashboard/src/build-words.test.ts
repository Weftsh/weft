import assert from "node:assert/strict";
import { test } from "node:test";

import { buildsWith, carriedBuild, dockerfileModeOf, nodeModeOf, savedBuild, setSettings } from "./build-words.ts";

test("lists only the settings a project sets, in the API's order, as the CLI words them", () => {
  assert.equal(setSettings(undefined), "");
  assert.equal(setSettings({}), "");
  assert.equal(
    setSettings({ output_directory: "public", build_command: "npm run build:site" }),
    "build command `npm run build:site`, output directory `public`",
  );
});

test("says where a build comes from, with or without the project's own settings", () => {
  assert.match(buildsWith(undefined), /^`vercel.json` in that folder/);
  assert.equal(
    buildsWith({ dev_command: "pnpm dev" }),
    "Its own development command `pnpm dev`, where `vercel.json` does not set the same; the framework Weft finds fills the rest. Each deployment lists what it did not use.",
  );
});

test("says what a save kept, and when it cleared them all", () => {
  assert.equal(
    savedBuild("site", { install_command: "npm ci" }),
    "Saved: the next build of site uses its own install command `npm ci`.",
  );
  assert.equal(
    savedBuild("site", undefined),
    "Saved: the next build of site runs what its repository or framework says.",
  );
});

test("names what an import carried from Vercel's dashboard, and says nothing when it carried nothing", () => {
  assert.equal(carriedBuild(undefined), undefined);
  assert.equal(
    carriedBuild({ build_command: "npm run build --if-present" }),
    "Carried the build settings made on Vercel's dashboard: build command `npm run build --if-present`.",
  );
});

test("describes custom Dockerfile paths and native-builder opt-out", () => {
  assert.equal(dockerfileModeOf(undefined), "auto");
  assert.equal(dockerfileModeOf({ dockerfile_path: "ci_cd/Dockerfile" }), "custom");
  assert.equal(dockerfileModeOf({ dockerfile_path: "none" }), "none");
  assert.equal(setSettings({ dockerfile_path: "ci_cd/Dockerfile" }), "Dockerfile `ci_cd/Dockerfile`");
  assert.equal(setSettings({ dockerfile_path: "none" }), "native builder (root Dockerfile skipped)");
  assert.match(buildsWith({ dockerfile_path: "ci_cd/Dockerfile" }), /^Buildah using `ci_cd\/Dockerfile`/);
  assert.match(buildsWith({ dockerfile_path: "none" }), /^Native framework detection \(root `Dockerfile` skipped\)/);
  assert.equal(
    savedBuild("lander", { dockerfile_path: "ci_cd/Dockerfile" }),
    "Saved: the next build of lander uses its own Dockerfile `ci_cd/Dockerfile`.",
  );
});

test("describes a Node version override and auto-detect", () => {
  assert.equal(nodeModeOf(undefined), "auto");
  assert.equal(nodeModeOf({}), "auto");
  assert.equal(nodeModeOf({ node_version: "20.x" }), "override");
  assert.equal(setSettings({ node_version: "22" }), "Node `22`");
  assert.equal(savedBuild("nuxt", { node_version: "22.x" }), "Saved: the next build of nuxt uses its own Node `22.x`.");
  assert.match(buildsWith({ node_version: "20", dockerfile_path: "none" }), /Node `20`/);
});
