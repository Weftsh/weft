export function signInUrl(next = "/"): string {
  // ruleid: path-checked-by-hand-in-a-browser
  const back = next.startsWith("/") && !next.startsWith("//") ? next : "/";
  // ok: path-checked-by-hand-in-a-browser
  const kept = LOCAL_PATH.test(next) ? next : "/";
  return `/v1/auth/github?next=${encodeURIComponent(back + kept)}`;
}
