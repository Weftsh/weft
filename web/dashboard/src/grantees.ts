// Who a project's access policy lets in, as the API names them (`team-members`, `org:acme`, `team:acme/design`,
// `user:octocat`, `share-links`), in words a person reads.

/** "Everyone in the GitHub organisation acme", for `org:acme`; a name the page does not know is shown as it is. */
export function describeGrantee(who: string): string {
  if (who === "team-members") return "Your team's members";
  if (who === "share-links") return "Anyone with a share link";
  const [kind, name] = [who.slice(0, who.indexOf(":")), who.slice(who.indexOf(":") + 1)];
  if (kind === "org") return `Everyone in the GitHub organisation ${name}`;
  if (kind === "team") return `The GitHub team ${name}`;
  if (kind === "user") return `The GitHub user ${name}`;
  return who;
}
