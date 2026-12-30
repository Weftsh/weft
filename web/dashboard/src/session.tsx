"use client";

// Who this browser is signed in as, and the frame every page sits in: the header, and what to show instead of the
// page when nobody is signed in (sign in with GitHub) or the person is on no team (how to be added). Before anything
// has answered, the mark of the browser's sign-in says which of the two to draw (decision 0259), and only that: who it
// is, and whether it still holds, is `auth.whoami`'s to say.

import { SIGN_OUT_URL, type WhoAmI } from "@weft/sdk";
import { Button, Notice } from "@weft/ui";
import { useEffect, useLayoutEffect, useState, useSyncExternalStore, type ReactNode } from "react";

import { AgentBridge } from "./agent-bridge.tsx";
import { asApiError } from "./api-error.ts";
import { inDemo, leftOut } from "./demo.ts";
import { later } from "./later.tsx";
import { MARKETPLACE_HREF, SERVERS_HREF, teamHref } from "./links.ts";
import { drawByMark } from "./mark.ts";
import { Navigation } from "./navigation.tsx";
import { SignIn } from "./sign-in.tsx";
import { sweep } from "./kept.ts";
import { DemoPart } from "./tab-code.ts";
import { began, drawWhoBefore, keptAnswer, onBeganAfresh, read } from "./use-operation.ts";

export type Session = (
  | { readonly state: "loading" | "signed-out" | "member" }
  | { readonly state: "on-no-team" | "unreachable"; readonly message: string }
) & {
  /** Who the member is. Without it the browser has the mark of a sign-in, and nothing said yet whose. */
  readonly me?: WhoAmI;
  /** Whether `auth.whoami` has answered. */
  readonly known?: true;
  /** Whether it said, of somebody signed out, that there is a demo to look around. */
  readonly offersDemo?: boolean;
};

/** What `auth.whoami` answering, or refusing, says about the session. */
function sessionOf(answer: { me: WhoAmI } | { thrown: unknown }): Session {
  if ("me" in answer) return { state: "member", me: answer.me, known: true };
  const { status, message, offersDemo } = asApiError(answer.thrown);
  if (status === 401) return { state: "signed-out", known: true, offersDemo };
  return { state: status === 403 ? "on-no-team" : "unreachable", message, known: true };
}

/** Who is signed in: as last seen at once, on a page opened from another and on one just loaded, or else whether anybody
 * is, by the browser's mark; then as the control plane says now. */
export function useSession(): Session {
  const [session, setSession] = useState<Session>(() => {
    const me = keptAnswer("auth.whoami", {});
    return me ? { state: "member", me, known: true } : { state: "loading" };
  });
  // A page just loaded is first drawn as its file has it, or React throws that away. This is after that, and before the
  // browser paints.
  useLayoutEffect(() => {
    drawByMark((marked) => setSession((was) => (was.known ? was : { state: marked ? "member" : "signed-out" })));
    drawWhoBefore((me) => setSession({ state: "member", me }));
  }, []);
  useEffect(() => {
    let current = true;
    read("auth.whoami", {}, "on-its-way").then(
      (me) => current && setSession(sessionOf({ me })),
      (thrown: unknown) => current && setSession(sessionOf({ thrown })),
    );
    return () => {
      current = false;
    };
  }, []);
  return session;
}

// Few are ever on no team: every page would carry what it says to them (decision 0042).
const OnNoTeam = later(() => import("./on-no-team.tsx").then((m) => m.OnNoTeam));
// No page needs it to be drawn, and one that cannot fetch it does without.
const AsItWas = later(
  () =>
    import("./as-it-was-line.tsx").then(
      (m) => m.AsItWas,
      () => () => null,
    ),
  true,
);
const FeedbackModal = later(() => import("./feedback-modal.tsx").then((m) => m.FeedbackModal), true);

function SignOut({ demo }: { demo: boolean }) {
  return (
    <form method="post" action={SIGN_OUT_URL}>
      <Button type="submit" variant="ghost" size="sm">
        {demo ? "Leave the demo" : "Sign out"}
      </Button>
    </form>
  );
}

/** The pages the header leads to, and Networks, which Projects leads to; a project's page counts as Projects. */
export type Page = "Projects" | "Servers" | "Marketplace" | "Team" | "Networks";

const PAGES: readonly { name: Page; href: string }[] = [
  { name: "Projects", href: "/" },
  { name: "Servers", href: SERVERS_HREF },
  { name: "Marketplace", href: MARKETPLACE_HREF },
  { name: "Team", href: teamHref() },
];

function Header({ session, page, demo }: { session: Session; page: Page; demo: boolean }) {
  const signedIn = session.state === "member" || session.state === "on-no-team";
  const under = page === "Networks" ? "Projects" : page;
  return (
    // In the demo it stays in sight, or its bar does (`globals.css`).
    <header data-demo={demo || undefined} className="border-b border-border bg-card">
      {/* On a phone the four links have a row of their own, below the name and Sign out: all of them fit it. */}
      <div className="mx-auto flex max-w-5xl flex-wrap items-center gap-x-5 px-4 md:h-14">
        <a href="/" className="flex h-12 items-center gap-2 font-semibold tracking-tight">
          <span aria-hidden="true" className="size-3 rotate-45 rounded-[2px] bg-accent" />
          Weft
        </a>
        {signedIn ? (
          <nav aria-label="Main" className="order-last flex w-full gap-5 text-sm md:order-none md:w-auto">
            {PAGES.map((link) => (
              <a
                key={link.name}
                href={link.href}
                aria-current={link.name === under ? "page" : undefined}
                className="py-2 text-muted-foreground hover:text-foreground aria-[current=page]:font-medium aria-[current=page]:text-foreground"
              >
                {link.name}
              </a>
            ))}
          </nav>
        ) : null}
        <div className="flex min-w-0 flex-1 items-center justify-end gap-2">
          {/* The place of the login, empty and busy until it is known who is signed in, on every page. Not the line that
              says "Loading…": a screen reader may keep quiet about what is busy. */}
          <span aria-busy={!session.known} className="truncate text-sm text-muted-foreground">
            {demo && session.me ? <DemoPart part="bar" /> : session.me?.login}
          </span>
          {signedIn ? <SignOut demo={demo} /> : null}
        </div>
      </div>
    </header>
  );
}

interface FrameProps {
  /** Without `me`, nothing said yet who is signed in. */
  children: (me: WhoAmI | undefined) => ReactNode;
  page?: Page;
}

/**
 * The page's frame; `children` is drawn for a member, with who they are once that is known, and stays the same page as it
 * comes. All of it starts anew once the session is found to act for another team, for none, or to be over, so nothing of
 * the old one stays: no list, no open form.
 */
export function Shell(props: FrameProps) {
  // Every page removes what another sign-in left, the sign-in page too: whoever signed out may have closed theirs.
  useEffect(sweep, []);
  return <Frame key={useSyncExternalStore(onBeganAfresh, began, began)} {...props} />;
}

function Frame({ children, page = "Projects" }: FrameProps) {
  const session = useSession();
  const [feedbackOpen, setFeedbackOpen] = useState(false);
  const demo = session.state === "member" && inDemo();
  return (
    <>
      <AgentBridge />
      <Navigation />
      <Header session={session} page={page} demo={demo} />
      <main className="relative mx-auto max-w-5xl px-4 py-8">
        {session.state === "member" ? <AsItWas /> : null}
        {/* Seen only until the page's scripts are there: then a page, or the sign-in page, stands under it. */}
        <div role="status" className={session.state === "loading" ? "text-sm text-muted-foreground" : "sr-only"}>
          {session.known ? null : "Loading…"}
        </div>
        {session.state === "signed-out" ? <SignIn offersDemo={session.offersDemo} /> : null}
        {session.state === "on-no-team" ? <OnNoTeam message={session.message} /> : null}
        {session.state === "unreachable" ? <Notice tone="error">{session.message}</Notice> : null}
        {demo && leftOut(page) ? <DemoPart part={page} /> : session.state === "member" ? children(session.me) : null}
      </main>
      {session.me && !demo ? (
        <footer className="mx-auto flex max-w-5xl justify-end px-4 pb-8">
          <Button type="button" variant="ghost" size="sm" onClick={() => setFeedbackOpen(true)}>
            Feedback
          </Button>
        </footer>
      ) : null}
      {feedbackOpen ? <FeedbackModal onClose={() => setFeedbackOpen(false)} /> : null}
    </>
  );
}
