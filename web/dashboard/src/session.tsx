"use client";

// Who this browser is signed in as, and the frame every page sits in: the header, and what to show instead of the
// page when nobody is signed in (sign in with GitHub) or the person is on no team (how to be added).

import { JOIN_URL, SIGN_OUT_URL, type WhoAmI } from "@weft/sdk";
import { Button, buttonClass, Card, Notice, Words } from "@weft/ui";
import { useEffect, useLayoutEffect, useState, useSyncExternalStore, type ReactNode } from "react";

import { AgentBridge } from "./agent-bridge.tsx";
import { later } from "./later.tsx";
import { MARKETPLACE_HREF, SERVERS_HREF, teamHref } from "./links.ts";
import { Navigation } from "./navigation.tsx";
import { SignIn } from "./sign-in.tsx";
import { sweep } from "./kept.ts";
import { asApiError, began, drawWhoBefore, keptAnswer, onBeganAfresh, read } from "./use-operation.ts";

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

/** Who is signed in: as last seen at once, on a page opened from another and on one just loaded, then as the control
 * plane says now. */
export function useSession(): Session {
  const [session, setSession] = useState<Session>(() => {
    const me = keptAnswer("auth.whoami", {});
    return me ? { state: "member", me } : { state: "loading" };
  });
  // A page just loaded is first drawn as its file has it, or React throws that away. This is after that, and before the
  // browser paints.
  useLayoutEffect(() => {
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
export type Page = "Projects" | "Servers" | "Marketplace" | "Team";

const PAGES: readonly { name: Page; href: string }[] = [
  { name: "Projects", href: "/" },
  { name: "Servers", href: SERVERS_HREF },
  { name: "Marketplace", href: MARKETPLACE_HREF },
  { name: "Team", href: teamHref() },
];

function Header({ login, signedIn, page }: { login?: string | undefined; signedIn: boolean; page: Page }) {
  return (
    <header className="border-b border-border bg-card">
      {/* On a phone the four links have a row of their own, below the name and Sign out: all of them fit it. */}
      <div className="mx-auto flex max-w-5xl flex-wrap items-center gap-x-5 px-4 md:h-14">
        <a href="/" className="flex h-12 items-center gap-2 font-semibold tracking-tight">
          <span aria-hidden="true" className="size-3 rotate-45 rounded-[2px] bg-accent" />
          Weft
        </a>
        {signedIn ? (
          <>
            <nav aria-label="Main" className="order-last flex w-full gap-5 text-sm md:order-none md:w-auto">
              {PAGES.map((link) => (
                <a
                  key={link.name}
                  href={link.href}
                  aria-current={link.name === page ? "page" : undefined}
                  className="py-2 text-muted-foreground hover:text-foreground aria-[current=page]:font-medium aria-[current=page]:text-foreground"
                >
                  {link.name}
                </a>
              ))}
            </nav>
            <div className="flex min-w-0 flex-1 items-center justify-end gap-2">
              <span className="truncate text-sm text-muted-foreground">{login}</span>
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

interface FrameProps {
  children: (me: WhoAmI) => ReactNode;
  page?: Page;
}

/**
 * The page's frame; `children` is drawn only for a member, with who they are. All of it starts anew once the session is
 * found to act for another team, for none, or to be over, so nothing of the old one stays: no list, no open form.
 */
export function Shell(props: FrameProps) {
  // Every page removes what another sign-in left, the sign-in page too: whoever signed out may have closed theirs.
  useEffect(sweep, []);
  return <Frame key={useSyncExternalStore(onBeganAfresh, began, began)} {...props} />;
}

function Frame({ children, page = "Projects" }: FrameProps) {
  const session = useSession();
  const [feedbackOpen, setFeedbackOpen] = useState(false);
  const signedIn = session.state === "member" || session.state === "on-no-team";
  return (
    <>
      <AgentBridge />
      <Navigation />
      <Header login={session.state === "member" ? session.me.login : undefined} signedIn={signedIn} page={page} />
      <main className="mx-auto max-w-5xl px-4 py-8">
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
