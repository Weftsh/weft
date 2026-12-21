// Project names are lowercase letters, digits and single hyphens — the same shape as every host they become.

/** A repository's name (`owner/name` or just `name`) as a project name the form can send. */
export function slugifyRepo(repo: string): string {
  const leaf = repo.includes("/") ? (repo.split("/").pop() ?? repo) : repo;
  return leaf
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .replace(/-{2,}/g, "-");
}

/** Calm preview of the free host a name will get once the project exists (scope is filled in on create). */
export function futureHost(name: string): string | undefined {
  const slug = name.trim().toLowerCase();
  if (!slug) return undefined;
  return `${slug}-…….weft.cx`;
}
