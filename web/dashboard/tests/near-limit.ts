// Which scenarios took more than half of the time they have. One grew by a look with axe at a time to 24 s of its 30,
// and nothing said so until a slow runner took it past them in a pull request that had not touched it (issue 1124). It
// only says it: how long a scenario takes is as much the machine's doing as its own, so it fails no run.

import type { Reporter, TestCase, TestResult } from "@playwright/test/reporter";

/** The part of its time a scenario may take before the run names it. */
const NEAR = 0.5;

export default class NearLimit implements Reporter {
  readonly #print: (line: string) => void;
  readonly #near: { readonly title: string; readonly took: number; readonly has: number }[] = [];

  constructor({ print = console.log }: { print?: (line: string) => void } = {}) {
    this.#print = print;
  }

  onTestEnd({ title, timeout }: Pick<TestCase, "title" | "timeout">, { duration }: Pick<TestResult, "duration">): void {
    // No limit is 0.
    if (timeout > 0 && duration > timeout * NEAR) this.#near.push({ title, took: duration, has: timeout });
  }

  onEnd(): void {
    if (this.#near.length === 0) return;
    this.#print("These took more than half of the time they have, so a slow machine can take them past it:");
    for (const { title, took, has } of this.#near.sort((a, b) => b.took / b.has - a.took / a.has)) {
      this.#print(`  ${(took / 1000).toFixed(1)} s of ${has / 1000} s: ${title}`);
    }
  }
}
