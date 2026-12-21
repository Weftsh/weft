"use client";

// A calm illustration beside sign-in: a repository turning into a live URL through four quiet stages.
// Motion is decorative; with prefers-reduced-motion the stages appear without delay (globals.css).

const STAGES = [
  { label: "Connect", detail: "acme/web-app", delay: "" },
  { label: "Build", detail: "npm run build", delay: "motion-safe:[animation-delay:180ms]" },
  { label: "Deploy", detail: "on your server", delay: "motion-safe:[animation-delay:360ms]" },
  { label: "Live", detail: "web-app.weft.cx", delay: "motion-safe:[animation-delay:540ms]" },
] as const;

export function SignInPreview() {
  return (
    <aside aria-label="How a first deploy looks" className="overflow-hidden rounded-lg border border-border bg-card">
      <div className="border-b border-border px-4 py-3">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">First deploy</p>
        <p className="mt-1 font-mono text-sm text-foreground">acme/web-app → web-app.weft.cx</p>
      </div>
      <ol className="grid gap-0 p-2 sm:p-3">
        {STAGES.map((stage, index) => (
          <li
            key={stage.label}
            className={`grid grid-cols-[auto_1fr] items-start gap-3 rounded-md px-2 py-2 motion-safe:animate-sign-in-stage ${stage.delay}`}
          >
            <span
              aria-hidden="true"
              className={`mt-0.5 flex size-6 items-center justify-center rounded-full border text-xs font-medium ${
                index === STAGES.length - 1
                  ? "border-good/40 bg-good/15 text-good"
                  : "border-border bg-muted text-muted-foreground"
              }`}
            >
              {index + 1}
            </span>
            <span className="min-w-0">
              <span className="block text-sm font-medium text-foreground">{stage.label}</span>
              <span className="block truncate font-mono text-xs text-muted-foreground">{stage.detail}</span>
            </span>
          </li>
        ))}
      </ol>
      <p className="border-t border-border px-4 py-3 text-xs text-muted-foreground">
        Your app answers on your own servers. Hosted previews use weft.cx; self-hosted keeps your domain.
      </p>
    </aside>
  );
}
