# @weftsh/app

What an app running on [Weft](https://weft.sh) uses of it: the project's files in the team's own bucket, and
background jobs. No dependencies; Node 18 or later, Bun and Deno.

```sh
npm install @weftsh/app
```

```js
import { blobs, jobs } from "@weftsh/app";

// Files, in the team's own bucket under blobs/<project>/. The bytes go straight to the bucket by a URL the
// control plane signs for that one file; Weft's key never goes with them.
await blobs.put("avatars/ada.png", bytes, { contentType: "image/png" });
const file = await blobs.get("avatars/ada.png"); // a Response, or null when there is no file
const link = await blobs.url("avatars/ada.png", { expires: 300 }); // anyone holding it may GET it for 5 minutes
const { blobs: listed, more } = await blobs.list({ prefix: "avatars/" });
await blobs.delete("avatars/ada.png");

// Background jobs: Weft POSTs the payload to this path on production, again until it answers 2xx.
await jobs.enqueue("/api/email", { to: "ada@example.com" }, { delay: 60, attempts: 5, idempotencyKey: "order-7" });
```

In the route a job is POSTed to, check the call is Weft's before doing the job:

```js
export async function POST(request) {
  if (!jobs.isFromWeft(request)) return new Response("not yours", { status: 401 });
  const job = await request.json();
  // Delivered at least once: x-weft-job-id says which job, to do it only once.
  return new Response("done");
}
```

`isFromWeft` takes the web's `Request`, or anything with Node's `headers` object (Express's `req`, Fastify's `request`).

## Settings

Weft sets `WEFT_TOKEN` (the app's own key), `WEFT_API_URL` and `WEFT_PROJECT` for every app it runs, and `blobs` and
`jobs` read them when called, so importing the package in a build needs none of them. `weft({ token, apiUrl,
project, fetch })` gives a pair with any of them set by hand: a person's or an agent's token in a script, say, for
what that token may do.

The app's key may keep production's files and queue production's jobs, for its own project and nothing else. A
preview's key is refused: a preview runs any branch's code.

## Errors

A refusal throws a `WeftError` with the HTTP `status`, a `code` (the API's, such as `forbidden`, `bucket` when the
bucket refused, or `not_configured` when a setting is missing) and why, in words. Neither the key nor a signed URL is
ever in a message.

## More

The guide: [weft.sh/docs/guide](https://weft.sh/docs/guide#commands-crons-jobs-and-files). The same operations are
`weft blobs` and `weft jobs` in the CLI, and tools of Weft's MCP server.

Licensed under the [Functional Source License, Version 1.1, ALv2 Future License](https://github.com/Weftsh/weft/blob/main/LICENSE.md).
