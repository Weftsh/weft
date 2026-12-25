// Project names are lowercase letters, digits and single hyphens — the same shape as every host they become.

/** Whether a project could be called this: the domain's `ProjectSlug`, a letter first and 30 characters at most. */
export function isProjectName(name: string): boolean {
  return name.length <= 30 && /^[a-z][a-z0-9]*(-[a-z0-9]+)*$/.test(name);
}
