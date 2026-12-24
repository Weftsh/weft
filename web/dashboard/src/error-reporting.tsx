"use client";

// Reports the dashboard's unhandled errors, once the page runs in the browser, and catches an error thrown while
// drawing the page: that one never reaches the window's listeners, and the page says so plainly instead.

import { Component, type ReactNode, useEffect } from "react";

import { listenForErrors, report } from "../errors/client-errors.ts";

interface Caught {
  failed: boolean;
}

class Boundary extends Component<{ children: ReactNode }, Caught> {
  override state: Caught = { failed: false };

  static getDerivedStateFromError(): Caught {
    return { failed: true };
  }

  override componentDidCatch(error: unknown): void {
    report(error);
  }

  override render(): ReactNode {
    if (!this.state.failed) return this.props.children;
    return (
      <main className="mx-auto max-w-md px-4 py-16 text-center">
        <h1 className="text-xl font-semibold">This page did not load</h1>
        <p className="mt-2 text-sm text-muted-foreground">Something went wrong while drawing it.</p>
        <p className="mt-6">
          <a href="/" className="inline-block py-0.5 font-medium text-accent underline underline-offset-4">
            Go to your projects
          </a>
        </p>
      </main>
    );
  }
}

export function ErrorReporting({ children }: { children: ReactNode }) {
  useEffect(() => {
    listenForErrors();
  }, []);
  return <Boundary>{children}</Boundary>;
}
