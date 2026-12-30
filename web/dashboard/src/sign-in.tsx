"use client";

// The signed-out home: a clear promise, Continue with GitHub for a first run, and a quiet way back for people
// who already use Weft. Beside it (below on a phone) a compact preview of a repo becoming a live URL.

import { signInUrl } from "@weft/sdk";
import { buttonClass } from "@weft/ui";
import { useEffect, useState, type ComponentType } from "react";

import { pathHere } from "./asked.ts";
import { hostedLinksHere } from "./hosted-links.ts";
import { DemoPart } from "./tab-code.ts";

/** `offersDemo`: whether there is a demo to look around, once `auth.whoami` has said. */
export function SignIn({ offersDemo = false }: { offersDemo?: boolean | undefined }) {
  const href = signInUrl(pathHere());
  const hosted = hostedLinksHere();
  // The picture's code comes after the page, as only somebody signed out sees it (decision 0042). Not with `later`,
  // which puts an error in place of the page when code does not load: the page is whole without its picture.
  const [Preview, setPreview] = useState<ComponentType>();
  useEffect(() => {
    import("./sign-in-preview.tsx").then(
      (m) => setPreview(() => m.SignInPreview),
      () => undefined,
    );
  }, []);
  // Below the card the picture has its room kept, a row of its own with a line to spare for fonts that wrap more,
  // however long the card is: a page that grew would get a scrollbar, and move. The picture does not stretch to fill it.
  return (
    <div className="mx-auto grid min-w-0 max-w-4xl content-start items-start gap-8 max-lg:grid-rows-[auto_minmax(26rem,auto)] lg:grid-cols-2 lg:gap-10">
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
        {/* The hosted Weft has a demo, so the line has its room there before it is known. */}
        {hosted || offersDemo ? (
          <p className="mt-3 flex h-6 justify-center text-sm lg:justify-start">
            {offersDemo ? <DemoPart part="way in" /> : null}
          </p>
        ) : null}
        {hosted ? (
          <p className="mt-3 text-sm text-muted-foreground">
            By signing in you agree to the{" "}
            <a href={hosted.terms} className="font-medium text-accent underline-offset-4 hover:underline">
              terms
            </a>
          </p>
        ) : null}
        <p className="mt-4 text-sm text-muted-foreground">
          Already use Weft?{" "}
          <a href={href} className="font-medium text-accent underline-offset-4 hover:underline">
            Sign in
          </a>
        </p>
        {hosted ? (
          <p className="mt-2 text-sm text-muted-foreground">
            What we keep about you:{" "}
            <a href={hosted.privacy} className="font-medium text-accent underline-offset-4 hover:underline">
              Privacy
            </a>
          </p>
        ) : null}
      </div>
      {Preview ? <Preview /> : null}
    </div>
  );
}
