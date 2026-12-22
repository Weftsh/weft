// What is decided of an app nobody can install yet, for a page of its own. An app with nothing here has no page until
// the catalog says it is available. From then on its page is written from the catalog, and what is said of it here is
// no longer read (content-marketplace-details.ts).

export interface PlannedApp {
  /** At most 65 characters, and 70 to 160, as every page's. */
  title: string;
  description: string;
  lead: string;
  /** What is decided, a line for each thing a person would ask about. */
  plan: readonly { what: string; how: string }[];
  /** What to do today in its place, shown beside what the command for it printed. */
  today: { title: string; body: string; link: string; terminal: string };
  /** The page's last words. */
  final: string;
}

/** Each line is from docs/decisions/0214: what it does not decide is not said here. */
export const PLANNED: Record<string, PlannedApp> = {
  neon: {
    title: "Self-Hosted Neon: planned, not built yet · Weft",
    description:
      "Postgres 16 on a server you own, its address set in your project and its dumps in your own bucket. Decided, and not built yet.",
    lead: "Postgres on a server you own, its address set in your project and its dumps in your own bucket. That is the plan: none of it is built, and nothing on this page can be installed yet.",
    plan: [
      {
        what: "The database",
        how: "The standard Postgres 16 image, in a container on one of your servers. Neon's own branches and scaling to zero are not in the plan.",
      },
      {
        what: "DATABASE_URL",
        how: "Set as a variable of each project you link. It never takes the place of one you set yourself, and previews get it only if you say so.",
      },
      {
        what: "Who reaches it",
        how: "The projects you link and nothing else, by a name that stays the same when the database moves to another of your servers.",
      },
      {
        what: "Dumps",
        how: "Made with pg_dump, when you ask or on a schedule, into an S3 bucket of your own. Weft lists the newest 50.",
      },
      {
        what: "A restore",
        how: "Puts back the dump you pick, in place of what the database holds. What was written after that dump is lost: there is no point-in-time restore in the plan.",
      },
      {
        what: "Deleting it",
        how: "The dumps stay in your bucket, and another database can be restored from them.",
      },
    ],
    today: {
      title: "The Postgres you have works today",
      body: "Weft runs no database for you, and a project does not need it to. Give it the address of the one you have, at a provider or on a server of yours. The command reads it from a file here, so it stays out of your shell's history.",
      link: "Environment variables, in the guide →",
      terminal: "Your own database, set for a project",
    },
    final: "Deploy with the Postgres you have",
  },
};
