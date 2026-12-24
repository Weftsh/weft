// A path the dashboard has no page for: said plainly, with the way back. Our own, and rendered on the server alone,
// so the page carries no inline styles its policy would have to allow (decision 0120) and adds no script.
export default function NotFound() {
  return (
    <main className="mx-auto max-w-md px-4 py-16 text-center">
      <h1 className="text-xl font-semibold">There is no page here</h1>
      <p className="mt-2 text-sm text-muted-foreground">The link may be old, or missing a part.</p>
      <p className="mt-6">
        <a href="/" className="inline-block py-0.5 font-medium text-accent underline underline-offset-4">
          Go to your projects
        </a>
      </p>
    </main>
  );
}
