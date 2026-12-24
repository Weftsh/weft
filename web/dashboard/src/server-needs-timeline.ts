// Whether a server's row draws its timeline. Apart from run-timeline.ts, so that the list of servers does not download
// the whole timeline to ask it: provision-run-timeline.tsx brings that once a server needs it (decision 0042).

export function serverNeedsTimeline(status: string): boolean {
  return status === "provisioning" || status === "not installed";
}
