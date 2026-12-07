// The operations this package calls, as `weft_contracts::OPERATIONS` has them: its method, its path and the inputs
// the path does not hold (`?` when optional), in the form `web/sdk/src/operations.ts` lists every route. A test
// holds each line here to that list, which a test of the contract holds to `OPERATIONS`, so this package cannot
// call a route the API lacks.

export const ROUTES = /** @type {const} */ ({
  "blobs.upload": ["POST", "/v1/projects/{name}/blobs", "path"],
  "blobs.url": ["GET", "/v1/projects/{name}/blobs/url", "path", "expires?"],
  "blobs.list": ["GET", "/v1/projects/{name}/blobs", "prefix?"],
  "blobs.delete": ["DELETE", "/v1/projects/{name}/blobs", "path"],
  "jobs.enqueue": ["POST", "/v1/projects/{name}/jobs", "path", "payload?", "delay?", "attempts?"],
});
