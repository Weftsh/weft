// @weftsh/app: what an app running on Weft uses of it (decision 0105). Its project's files in the team's own bucket,
// moved by signed URLs (decision 0058), and background jobs (decision 0057), with the key Weft gives every app:
//
//   import { blobs, jobs } from "@weftsh/app";
//   await blobs.put("avatars/ada.png", bytes, { contentType: "image/png" });
//   await jobs.enqueue("/api/email", { to: "ada@example.com" });
//
// `blobs` and `jobs` read `WEFT_TOKEN`, `WEFT_API_URL` and `WEFT_PROJECT` when called; `weft({ ... })` gives a pair
// with any of them set by hand (another project, a script outside Weft, a `fetch` of your own).

import { blobsWith } from "./blobs.mjs";
import { settings } from "./client.mjs";
import { jobsWith } from "./jobs.mjs";

export { WeftError } from "./client.mjs";

/** @typedef {import("./client.mjs").Options} Options */
/** @typedef {import("./blobs.mjs").Body} Body */
/** @typedef {import("./blobs.mjs").BlobList} BlobList */
/** @typedef {import("./blobs.mjs").BlobView} BlobView */
/** @typedef {import("./blobs.mjs").PutOptions} PutOptions */
/** @typedef {import("./blobs.mjs").UrlOptions} UrlOptions */
/** @typedef {import("./jobs.mjs").Job} Job */
/** @typedef {import("./jobs.mjs").EnqueueOptions} EnqueueOptions */
/** @typedef {import("./jobs.mjs").Incoming} Incoming */

/**
 * Blobs and jobs with `options`, and the environment for what they leave out.
 * @param {Options} [options]
 */
export function weft(options = {}) {
  const at = () => settings(options);
  return { blobs: blobsWith(at), jobs: jobsWith(at) };
}

const fromEnvironment = weft();

/** The project's files, with the app's own key. */
export const blobs = fromEnvironment.blobs;

/** The project's background jobs, with the app's own key. */
export const jobs = fromEnvironment.jobs;
