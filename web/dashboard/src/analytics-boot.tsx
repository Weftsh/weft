"use client";

// Starts product analytics once the page runs in the browser, and joins the visitor the site knew to their
// team when sign-in says who they are (issue 2573). Renders nothing of its own.

import { useEffect, type ReactNode } from "react";

import { bootAnalytics, identifyFrom } from "./analytics.ts";
import { useSession } from "./session.tsx";

export function Analytics({ children }: { children: ReactNode }) {
  const session = useSession();
  useEffect(() => {
    void bootAnalytics();
  }, []);
  useEffect(() => {
    void identifyFrom(session.me);
  }, [session.me]);
  return <>{children}</>;
}
