// What the new project's form makes of a name. Apart from project-name.ts, which every page loads: a bundler keeps all of
// a module's used exports together, so the form's would be in each page's first visit (decision 0042).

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
