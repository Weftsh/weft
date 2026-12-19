"use client";

// Who this browser is signed in as, and the frame every page sits in: the header, and what to show instead of the
// page when nobody is signed in (sign in with GitHub) or the person is on no team (how to be added).

import { SIGN_OUT_URL, signInUrl, type WhoAmI } from "@weft/sdk";
import { Button, buttonClass, Card, Notice, Words } from "@weft/ui";
import { useEffect, useState, type ReactNode } from "react";

import { AgentBridge } from "./agent-bridge.tsx";
import { later } from "./later.tsx";
import { SERVERS_HREF, teamHref } from "./links.ts";
import { Navigation } from "./navigation.tsx";
import { asApiError, keptAnswer, read } from "./use-operation.ts";

export type Session =
  | { readonly state: "loading" }
  | { readonly state: "signed-out" }
  | { readonly state: "on-no-team"; readonly message: string }
  | { readonly state: "member"; readonly me: WhoAmI }
  | { readonly state: "unreachable"; readonly message: string };

/** What `auth.whoami` answering, or refusing, says about the session. */
function sessionOf(answer: { me: WhoAmI } | { thrown: unknown }): Session {
  if ("me" in answer) return { state: "member", me: answer.me };
  const error = asApiError(answer.thrown);
  if (error.status === 401) return { state: "signed-out" };
  if (error.status === 403) return { state: "on-no-team", message: error.message };
  return { state: "unreachable", message: error.message };
}

/** Who is signed in: as last seen at once on a page opened from another, then as the control plane says now. */
export function useSession(): Session {
  const [session, setSession] = useState<Session>(() => {
    const me = keptAnswer("auth.whoami", {});
    return me ? { state: "member", me } : { state: "loading" };
  });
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

const FeedbackModal = later(() => import("./feedback-modal.tsx").then((m) => m.FeedbackModal), true);

function SignOut() {
  return (
    <form method="post" action={SIGN_OUT_URL}>
      <Button type="submit" variant="ghost" size="sm">
        Sign out
      </Button>
    </form>
  );
}

function SignIn() {
  const here = typeof window === "undefined" ? "/" : window.location.pathname + window.location.search;
  return (
    <Card className="mx-auto max-w-md text-center">
      <h1 className="text-xl font-semibold">Sign in to Weft</h1>
      <p className="mt-2 text-sm text-muted-foreground">
        Your team&apos;s projects, deployments, variables and domains, on the servers you bring.
      </p>
      <a href={signInUrl(here)} className={`${buttonClass("primary")} mt-6 w-full`}>
        Sign in with GitHub
      </a>
    </Card>
  );
}

/** The pages the header leads to; a project's page counts as Projects. */
export type Page = "projects" | "servers" | "team";

const PAGES: readonly { id: Page; label: string; href: string }[] = [
  { id: "projects", label: "Projects", href: "/" },
  { id: "servers", label: "Servers", href: SERVERS_HREF },
  { id: "team", label: "Team", href: teamHref() },
];

function Header({
  login,
  signedIn,
  onFeedback,
  page,
}: {
  login?: string | undefined;
  signedIn: boolean;
  onFeedback?: (() => void) | undefined;
  page: Page;
}) {
  return (
    <header className="border-b border-border bg-card">
      <div className="mx-auto flex h-14 max-w-5xl items-center justify-between gap-3 px-4">
        <nav aria-label="Main" className="flex min-w-0 items-center gap-5">
          <a href="/" className="flex items-center gap-2 font-semibold tracking-tight">
            <span aria-hidden="true" className="inline-block size-3 rotate-45 rounded-[2px] bg-accent" />
            Weft
          </a>
          {signedIn
            ? PAGES.map((link) => (
                <a
                  key={link.id}
                  href={link.href}
                  aria-current={link.id === page ? "page" : undefined}
                  className="text-sm text-muted-foreground hover:text-foreground aria-[current=page]:font-medium aria-[current=page]:text-foreground"
                >
                  {link.label}
                </a>
              ))
            : null}
        </nav>
        {signedIn ? (
          <div className="flex min-w-0 items-center gap-2">
            {/* On a phone the header's links come first: who is signed in shows from the small breakpoint up. */}
            {login ? <span className="hidden truncate text-sm text-muted-foreground sm:inline">{login}</span> : null}
            {onFeedback ? (
              <Button type="button" variant="ghost" size="sm" className="hidden sm:inline-flex" onClick={onFeedback}>
                Feedback
              </Button>
            ) : null}
            <SignOut />
          </div>
        ) : null}
      </div>
    </header>
  );
}

/** The page's frame; `children` is drawn only for a member, with who they are. */
export function Shell({ children, page = "projects" }: { children: (me: WhoAmI) => ReactNode; page?: Page }) {
  const session = useSession();
  const [feedbackOpen, setFeedbackOpen] = useState(false);
  const signedIn = session.state === "member" || session.state === "on-no-team";
  const openFeedback = session.state === "member" ? () => setFeedbackOpen(true) : undefined;
  return (
    <>
      <AgentBridge />
      <Navigation />
      <Header
        login={session.state === "member" ? session.me.login : undefined}
        signedIn={signedIn}
        onFeedback={openFeedback}
        page={page}
      />
      <main className="mx-auto max-w-5xl px-4 py-8">
        {session.state === "loading" ? (
          <p aria-busy="true" className="text-sm text-muted-foreground">
            Loading…
          </p>
        ) : null}
        {session.state === "signed-out" ? <SignIn /> : null}
        {session.state === "on-no-team" ? (
          <Card className="mx-auto max-w-lg" title="You are not on a team yet">
            <p className="text-sm">
              <Words text={session.message} />
            </p>
            <p className="mt-2 text-sm text-muted-foreground">
              Once you are added, reload this page. Each team has its own servers; nothing is shared between teams.
            </p>
          </Card>
        ) : null}
        {session.state === "unreachable" ? <Notice tone="error">{session.message}</Notice> : null}
        {session.state === "member" ? children(session.me) : null}
      </main>
      {openFeedback ? (
        <footer className="mx-auto max-w-5xl px-4 pb-8 text-center sm:hidden">
          <Button type="button" variant="ghost" size="sm" onClick={openFeedback}>
            Feedback
          </Button>
        </footer>
      ) : null}
      {feedbackOpen ? <FeedbackModal onClose={() => setFeedbackOpen(false)} /> : null}
    </>
  );
}
