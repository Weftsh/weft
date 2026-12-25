// The installs this tab pressed a button for, by server. Only the page that pressed one knows that it runs (decision
// 0224), so this is kept outside the servers' rows: whoever opens another page of the dashboard and comes back still
// sees it, and why it was refused. One runs at a time for each server, whichever button began it. They go with
// everything else once the tab acts for another team. The buttons' own file sends the install, where
// `browser-agent.test.ts` holds them to be a person's, so no password comes here (decision 0070).

import type { ServerInstalled } from "@weft/sdk";
import { useSyncExternalStore } from "react";

import { asApiError } from "./api-error.ts";
import { onBeganAfresh } from "./use-operation.ts";

/** How Weft signs in to install: with its own key, or once with a password. */
export type Way = "key" | "password";

export type Install =
  /** Weft is at it, since this moment. */
  | { readonly state: "running"; readonly way: Way; readonly since: number }
  /** The server has Weft, and shows as online once its agent calls in. */
  | { readonly state: "installed"; readonly way: Way; readonly since: number; readonly installed: ServerInstalled }
  | { readonly state: "refused"; readonly way: Way; readonly why: string };

const installs = new Map<string, Install>();
const readers = new Set<() => void>();

function tell(): void {
  for (const reader of readers) reader();
}

function keep(id: string, install: Install): void {
  installs.set(id, install);
  tell();
}

onBeganAfresh(() => {
  installs.clear();
  tell();
});

/** What this tab knows of installing Weft on this server. */
export function installOf(id: string): Install | undefined {
  return installs.get(id);
}

/** Installs Weft on it by `send`, unless an install this tab began still runs there. Whether it was, once it ended. */
export async function install(id: string, way: Way, send: () => Promise<ServerInstalled>): Promise<boolean> {
  if (installOf(id)?.state === "running") return false;
  const running: Install = { state: "running", way, since: Date.now() };
  keep(id, running);
  let ended: Install;
  try {
    ended = { ...running, state: "installed", installed: await send() };
  } catch (thrown) {
    ended = { state: "refused", way, why: asApiError(thrown).message };
  }
  // Not once the tab began afresh: what it answers is then another team's.
  if (installOf(id) === running) keep(id, ended);
  return ended.state === "installed";
}

/** Drops what is known of it, once there is nothing left to wait for. */
export function forgetInstall(id: string): void {
  if (installs.delete(id)) tell();
}

function onInstalls(reader: () => void): () => void {
  readers.add(reader);
  return () => {
    readers.delete(reader);
  };
}

export function useInstall(id: string): Install | undefined {
  const now = () => installOf(id);
  return useSyncExternalStore(onInstalls, now, now);
}
