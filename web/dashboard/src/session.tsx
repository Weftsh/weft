"use client";

// Who this browser is signed in as, and the frame every page sits in: the header, and what to show instead of the
// page when nobody is signed in (sign in with GitHub) or the person is on no team (how to be added).

import { JOIN_URL, SIGN_OUT_URL, type WhoAmI } from "@weft/sdk";
import { Button, buttonClass, Card, Notice, Words } from "@weft/ui";
import { useEffect, useState, type ReactNode } from "react";

import { AgentBridge } from "./agent-bridge.tsx";
import { later } from "./later.tsx";
import { MARKETPLACE_HREF, SERVERS_HREF, teamHref } from "./links.ts";
import { Navigation } from "./navigation.tsx";
import { SignIn } from "./sign-in.tsx";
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

/** The pages the header leads to; a project's page counts as Projects. */
export type Page = "projects" | "servers" | "marketplace" | "team";

const PAGES: readonly { id: Page; label: string; href: string }[] = [
  { id: "projects", label: "Projects", href: "/" },
  { id: "servers", label: "Servers", href: SERVERS_HREF },
  { id: "marketplace", label: "Marketplace", href: MARKETPLACE_HREF },
  { id: "team", label: "Team", href: teamHref() },
];

function Header({ login, signedIn, page }: { login?: string | undefined; signedIn: boolean; page: Page }) {
  return (
    <header className="border-b border-border bg-card">
      {/* Layout classes live in globals.css (`.shell-header*`) so long grid utilities stay out of the
          shared JS budget. Wraps under brand below md; one row from md up. */}
      <div className={signedIn ? "shell-header" : "shell-header shell-header--bare"}>
        <a href="/" className="shell-header-brand">
          <span aria-hidden="true" className="inline-block size-3 rotate-45 rounded-[2px] bg-accent" />
          Weft
        </a>
        {signedIn ? (
          <>
            <nav aria-label="Main" className="shell-header-nav">
              {PAGES.map((link) => (
                <a
                  key={link.id}
                  href={link.href}
                  aria-current={link.id === page ? "page" : undefined}
                  className="shrink-0 text-muted-foreground hover:text-foreground aria-[current=page]:font-medium aria-[current=page]:text-foreground"
                >
                  {link.label}
                </a>
              ))}
            </nav>
            <div className="shell-header-account">
              {login ? (
                <span className="hidden max-w-36 truncate text-sm text-muted-foreground sm:inline">{login}</span>
              ) : null}
              <SignOut />
            </div>
          </>
        ) : null}
      </div>
    </header>
  );
}

/** Someone signed in and on no team: how to be on one, or the way to answer a team that asked them. */
function OnNoTeam({ message }: { message: string }) {
  if (message.includes(JOIN_URL)) {
    return (
      <Card className="mx-auto max-w-lg" title="You are asked onto a team">
        <p className="text-sm">
          Say yes to it, or start a team of your own: either way, you say before anything is made.
        </p>
        <a href={JOIN_URL} className={`${buttonClass("primary")} mt-4`}>
          See who asked
        </a>
      </Card>
    );
  }
  return (
    <Card className="mx-auto max-w-lg" title="You are not on a team yet">
      <p className="text-sm">
        <Words text={message} />
      </p>
      <p className="mt-2 text-sm text-muted-foreground">
        Once you are added, reload this page. Each team has its own servers; nothing is shared between teams.
      </p>
    </Card>
  );
}

/** The page's frame; `children` is drawn only for a member, with who they are. */
export function Shell({ children, page = "projects" }: { children: (me: WhoAmI) => ReactNode; page?: Page }) {
  const session = useSession();
  const [feedbackOpen, setFeedbackOpen] = useState(false);
  const signedIn = session.state === "member" || session.state === "on-no-team";
  return (
    <>
      <AgentBridge />
      <Navigation />
      <Header login={session.state === "member" ? session.me.login : undefined} signedIn={signedIn} page={page} />
      <main className="mx-auto min-w-0 max-w-5xl overflow-x-clip px-4 py-8">
        {session.state === "loading" ? (
          <p aria-busy="true" className="text-sm text-muted-foreground">
            Loading…
          </p>
        ) : null}
        {session.state === "signed-out" ? <SignIn /> : null}
        {session.state === "on-no-team" ? <OnNoTeam message={session.message} /> : null}
        {session.state === "unreachable" ? <Notice tone="error">{session.message}</Notice> : null}
        {session.state === "member" ? children(session.me) : null}
      </main>
      {session.state === "member" ? (
        <footer className="mx-auto flex min-w-0 max-w-5xl justify-end overflow-hidden px-4 pb-8">
          <Button type="button" variant="ghost" size="sm" onClick={() => setFeedbackOpen(true)}>
            Feedback
          </Button>
        </footer>
      ) : null}
      {feedbackOpen ? <FeedbackModal onClose={() => setFeedbackOpen(false)} /> : null}
    </>
  );
}
