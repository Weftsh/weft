// Project names are lowercase letters, digits and single hyphens — the same shape as every host they become.

/** Whether a project could be called this: the domain's `ProjectSlug`, a letter first and 30 characters at most. */
export function isProjectName(name: string): boolean {
  return name.length <= 30 && /^[a-z][a-z0-9]*(-[a-z0-9]+)*$/.test(name);
}

/** A repository's name (`owner/name` or just `name`) as a project name the form can send. */
export function slugifyRepo(repo: string): string {
  const leaf = repo.includes("/") ? (repo.split("/").pop() ?? repo) : repo;
  return leaf
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .replace(/-{2,}/g, "-");
}

/** Calm preview of the free host a name will get once the project exists (scope is filled in on create), under the
 * domain `whoami` said. None where it has not said one: a guess would name an address that never answers. */
export function futureHost(name: string, appsDomain: string | undefined): string | undefined {
  const slug = name.trim().toLowerCase();
  if (!slug || !appsDomain) return undefined;
  return `${slug}-…….${appsDomain}`;
}
