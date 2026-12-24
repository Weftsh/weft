// Whether a server's row draws its timeline: while Weft makes it in a cloud, and while this page installs it. One that
// waits for a person to add its key has none: Weft is not at work on it (decision 0224). Apart from run-timeline.ts, so
// that the list of servers does not download the whole timeline to ask it: provision-run-timeline.tsx brings that once
// a server needs it (decision 0042).

export function serverNeedsTimeline(status: string, installing: boolean): boolean {
  return status === "provisioning" || (status === "not installed" && installing);
}
