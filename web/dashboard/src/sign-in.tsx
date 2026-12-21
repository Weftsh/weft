"use client";

// The signed-out home: a clear promise, Continue with GitHub for a first run, and a quiet way back for people
// who already use Weft. Beside it (below on a phone) a compact preview of a repo becoming a live URL.

import { signInUrl } from "@weft/sdk";
import { buttonClass } from "@weft/ui";

import { SignInPreview } from "./sign-in-preview.tsx";

export function SignIn() {
  const here = typeof window === "undefined" ? "/" : window.location.pathname + window.location.search;
  const href = signInUrl(here);
  return (
    <div className="mx-auto grid min-w-0 max-w-4xl gap-8 lg:grid-cols-2 lg:items-start lg:gap-10">
      <div className="min-w-0 rounded-lg border border-border bg-card px-5 py-8 text-center sm:px-8 sm:py-10 lg:text-left">
        <p className="flex items-center justify-center gap-2 font-semibold tracking-tight lg:justify-start">
          <span aria-hidden="true" className="inline-block size-3 rotate-45 rounded-[2px] bg-accent" />
          Weft
        </p>
        <h1 className="mt-5 text-2xl font-semibold tracking-tight text-foreground sm:text-3xl">
          Your app, live on your own servers
        </h1>
        <p className="mt-3 text-sm text-muted-foreground sm:text-base">
          First deploy in about 5 minutes. Connect a server, pick a repository, and open the URL.
        </p>
        <a href={href} className={`${buttonClass("primary")} mt-8 w-full sm:w-auto`}>
          Continue with GitHub
        </a>
        <p className="mt-4 text-sm text-muted-foreground">
          Already use Weft?{" "}
          <a href={href} className="font-medium text-accent underline-offset-4 hover:underline">
            Sign in
          </a>
        </p>
      </div>
      <SignInPreview />
    </div>
  );
}
