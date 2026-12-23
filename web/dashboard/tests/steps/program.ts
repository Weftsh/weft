// A program on the person's own computer waiting for its sign-in, as `weft login` and an MCP client wait (decisions
// 0013 and 0161): it listens on 127.0.0.1, on a port the system picks, and keeps the query of every request the
// browser is sent on to it, which the icon a browser asks for by itself is not.

import { createHash } from "node:crypto";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";

export interface Program {
  /** The port it listens on. */
  readonly port: number;
  /** Each request's query, in the order they came. */
  readonly heard: URLSearchParams[];
  readonly close: () => Promise<void>;
}

/** The challenge of a verifier the program keeps, which proves the code it is handed is its own. */
export const challengeOf = (verifier: string) => createHash("sha256").update(verifier).digest("base64url");

export async function listening(): Promise<Program> {
  const heard: URLSearchParams[] = [];
  const server: Server = createServer((request, response) => {
    const url = new globalThis.URL(request.url ?? "/", "http://127.0.0.1");
    if (url.pathname !== "/favicon.ico") heard.push(url.searchParams);
    response.writeHead(200, { "content-type": "text/plain" });
    response.end("You can close this tab.");
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  const close = (): Promise<void> => new Promise((resolve) => server.close(() => resolve()));
  return { port, heard, close };
}
