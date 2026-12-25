"use client";

// A part of a page whose code loads when it is first drawn, or sooner when asked (`preload`): tabs, and forms below
// what a visit is for, so a page's first visit keeps to its JavaScript budget (decision 0042). Unlike `next/dynamic`,
// a part whose code is already here is drawn at once: React keeps a fallback on screen for 300 ms once it shows one,
// which a tab whose code came while the browser was idle has no reason to wait for.

import { createElement, lazy, Suspense, useEffect, useState, type ComponentType, type ReactElement } from "react";

import { Loading } from "./loading.tsx";
import { SLOW_MS } from "./old-answer.tsx";
import { oncePainted } from "./painted.ts";

export interface Later<P> {
  (props: P): ReactElement;
  /** Fetches the code now; if that fails, drawing the part tries again and shows why. */
  preload(): void;
  /** Fetches the code now, and ends once drawing the part shows it, or why it could not be fetched. */
  there(): Promise<void>;
  /** Whether the code is here, so that drawing the part shows it at once. */
  isHere(): boolean;
}

/** `quiet`: nothing is shown while its code loads, for a part too small to say it is loading (a line on a row). */
export function later<P extends object>(load: () => Promise<ComponentType<P>>, quiet = false): Later<P> {
  let loaded: ComponentType<P> | undefined;
  let loading: Promise<ComponentType<P>> | undefined;
  const bring = (): Promise<ComponentType<P>> => {
    loading ??= load().then(
      (component) => (loaded = component),
      (error: unknown) => {
        loading = undefined;
        throw error;
      },
    );
    return loading;
  };
  const Lazy = lazy(() => oncePainted(bring).then((component) => ({ default: component })));
  function Drawn(props: P): ReactElement {
    // Decided once per mount, so a part drawn while its code loaded is never swapped (and its state lost) after.
    const [ready] = useState(() => loaded);
    if (ready) return createElement(ready, props);
    const fallback = quiet ? null : createElement(Loading);
    return createElement(Suspense, { fallback }, createElement(Lazy as ComponentType<P>, props));
  }
  const there = () =>
    oncePainted(bring).then(
      () => undefined,
      () => undefined,
    );
  return Object.assign(Drawn, { preload: () => void there(), there, isHere: () => loaded !== undefined });
}

/** Whether a page that waits for the code of `part`, once it is `wanted`, need wait no longer: it is here, or cannot be
 * fetched, which drawing the part says, or is late. */
export function useCodeOf(part: Pick<Later<never>, "there" | "isHere">, wanted = true): boolean {
  const [there, setThere] = useState(() => part.isHere());
  useEffect(() => {
    if (!wanted) return;
    const waited = () => setThere(true);
    const timer = setTimeout(waited, SLOW_MS);
    void part.there().then(waited);
    return () => clearTimeout(timer);
  }, [part, wanted]);
  return there;
}
