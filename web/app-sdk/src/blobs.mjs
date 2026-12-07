// A project's files in its team's own bucket (decision 0058). The control plane signs a URL for one method on one
// file and the bytes go straight between this process and the bucket: the request to the bucket carries the
// signed URL alone, never the Weft key.

import { bucketRefused, call } from "./client.mjs";

/** @typedef {import("./client.mjs").Settings} Settings */

/**
 * A file, as a listing shows it.
 * @typedef {object} BlobView
 * @property {string} path
 * @property {number} size Its size in bytes.
 * @property {number} [modified] When it was last written, in milliseconds since the Unix epoch, when the bucket says.
 */

/**
 * The first thousand files under a prefix, by path, and whether more matched.
 * @typedef {object} BlobList
 * @property {string} project
 * @property {string} prefix
 * @property {BlobView[]} blobs
 * @property {boolean} more
 */

/**
 * What a file's bytes may be: anything whose length is known before it is sent, as S3 needs a `PUT`'s length.
 * @typedef {string | ArrayBuffer | ArrayBufferView | Blob} Body
 */

/**
 * @typedef {object} PutOptions
 * @property {string} [contentType] What the bucket answers as the file's `content-type`.
 * @property {string} [idempotencyKey] The key a retried request for an upload URL is known by.
 */

/**
 * @typedef {object} UrlOptions
 * @property {number} [expires] For how many seconds the URL works: an hour when left out, at most 7 days.
 */

/**
 * The blob operations, with `settings` read at each call.
 * @param {() => Settings} settings
 */
export function blobsWith(settings) {
  return {
    /**
     * Keeps `body` at `path` (`avatars/ada.png`), replacing what was there.
     * @param {string} path
     * @param {Body} body
     * @param {PutOptions} [options]
     * @returns {Promise<void>}
     */
    async put(path, body, options = {}) {
      const at = settings();
      const signed = await call(at, "blobs.upload", { path }, options);
      /** @type {Record<string, string>} */
      const headers = options.contentType ? { "content-type": options.contentType } : {};
      const answer = await at.fetch(signed.url, { method: "PUT", headers, body: /** @type {BodyInit} */ (body) });
      if (!answer.ok) throw await bucketRefused(answer, `the upload of ${path}`);
      await answer.body?.cancel();
    },

    /**
     * The file at `path`, as the bucket answers it (read it with `.text()`, `.arrayBuffer()` or `.body`), or `null`
     * when there is none.
     * @param {string} path
     * @returns {Promise<Response | null>}
     */
    async get(path) {
      const at = settings();
      const signed = await call(at, "blobs.url", { path, expires: 60 });
      const answer = await at.fetch(signed.url);
      if (answer.status === 404) {
        await answer.body?.cancel();
        return null;
      }
      if (!answer.ok) throw await bucketRefused(answer, `the download of ${path}`);
      return answer;
    },

    /**
     * A URL anyone holding it may `GET` the file at `path` from, until it expires: hand it to a browser, keep it out
     * of logs.
     * @param {string} path
     * @param {UrlOptions} [options]
     * @returns {Promise<string>}
     */
    async url(path, options = {}) {
      const signed = await call(settings(), "blobs.url", { path, expires: options.expires });
      return signed.url;
    },

    /**
     * The files whose paths start with `prefix` (every file when left out), by path.
     * @param {{ prefix?: string }} [options]
     * @returns {Promise<BlobList>}
     */
    async list(options = {}) {
      return call(settings(), "blobs.list", { prefix: options.prefix });
    },

    /**
     * Removes the file at `path`, whether or not it was there.
     * @param {string} path
     * @param {{ idempotencyKey?: string }} [options]
     * @returns {Promise<void>}
     */
    async delete(path, options = {}) {
      await call(settings(), "blobs.delete", { path }, options);
    },
  };
}
