/** Split owner/name so the repository name can sit on its own line when the picker row is narrow. */
export function repoParts(repo: string): { owner: string; name: string } {
  const slash = repo.lastIndexOf("/");
  if (slash <= 0) return { owner: "", name: repo };
  return { owner: repo.slice(0, slash), name: repo.slice(slash + 1) };
}
