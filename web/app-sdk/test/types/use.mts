// What a TypeScript app sees of @weftsh/app: the declarations the package ships (types/, made at prepack), checked
// as a project of their own with nothing of the SDK's sources in reach, so a name they use without declaring it
// fails here rather than in someone's app. Type-checked, never run.

import { blobs, jobs, weft, WeftError, type BlobList, type Body, type Job, type PutOptions } from "@weftsh/app";
import type { IncomingMessage } from "node:http";

const body: Body = new Uint8Array([1, 2, 3]);
const put: PutOptions = { contentType: "image/png", idempotencyKey: "k" };
await blobs.put("avatars/ada.png", body, put);
const file: Response | null = await blobs.get("avatars/ada.png");
const link: string = await blobs.url("avatars/ada.png", { expires: 60 });
const listed: BlobList = await blobs.list({ prefix: "avatars/" });
await blobs.delete("avatars/ada.png", { idempotencyKey: "k" });

const job: Job = await jobs.enqueue("/api/email", { to: "ada@example.com" }, { delay: 30, attempts: 3 });
const fromFetch: boolean = jobs.isFromWeft(new Request("https://shop.example/api/email"));
const fromNode: boolean = jobs.isFromWeft({ headers: {} as IncomingMessage["headers"] });

const other = weft({ token: "t", apiUrl: "https://api.weft.sh", project: "other", fetch });
const failed: unknown = new WeftError(401, "unauthorized", "no");

export const seen = [file, link, listed.blobs[0]?.size, job.id, fromFetch, fromNode, other.blobs, failed];
