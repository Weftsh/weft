/** Split owner/name so the picker can style the owner and leaf name apart while keeping one accessible label. */
export function repoParts(repo: string): { owner: string; name: string } {
  const slash = repo.lastIndexOf("/");
  if (slash <= 0) return { owner: "", name: repo };
  return { owner: repo.slice(0, slash), name: repo.slice(slash + 1) };
}
