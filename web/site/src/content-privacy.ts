// What /privacy says, the text Lundin agreed to in #559, #1095 and #1338: a change to it is theirs to agree to, and
// changes `updated`. `cargo xtask check` holds the numbers, row by row as they are written here, and what a team is sent
// to PostHog as to the code's (xtask/src/privacy_page.rs).

export const PRIVACY_PAGE = {
  path: "/privacy",
  title: "Privacy: what Weft keeps, and for how long · Weft",
  description:
    "What weft.sh and the hosted Weft keep about you, how long they keep it, who else handles it, and how to get a copy of it or have it deleted.",
} as const;

/** One of a list: what it is about, when it says so first, then the rest of its line, as it goes on from there. */
interface Item {
  readonly name?: string;
  readonly rest: string;
}

/** A piece of a part: a paragraph, a list, or how long each thing is kept. */
export type Piece =
  | { readonly text: string }
  | { readonly items: readonly Item[] }
  | { readonly periods: readonly { readonly name: string; readonly period: string }[] };

/** A page of words alone, as `pages/[words].astro` sets it. */
export interface Words {
  readonly headline: string;
  readonly updated?: string;
  readonly lead: readonly string[];
  readonly short?: { readonly id: string; readonly title: string; readonly lines: readonly string[] };
  readonly parts: readonly { readonly id: string; readonly title: string; readonly pieces: readonly Piece[] }[];
}

export const PRIVACY = {
  headline: "Privacy",
  updated: "27 December 2026",
  lead: [
    "Weft is run by AdminRemix LLC. Questions, or a request about your data: support@weft.sh.",
    "This page covers weft.sh and the hosted Weft at app.weft.sh. If you run Weft yourself, it sends us nothing.",
  ],
  short: {
    id: "in-short",
    title: "In short",
    lines: [
      "Your code, builds and files stay on your servers and in your own storage. App logs and build output are sent to us, so we can show them to you.",
      "We do not sell your data, and we do not use advertising trackers.",
      "We use PostHog to see how the site and the product are used.",
    ],
  },
  parts: [
    {
      id: "visit",
      title: "When you visit weft.sh",
      pieces: [
        {
          text: "PostHog records the pages you open, the buttons you press, errors, the site or campaign you came from, your browser and device, and your IP address with the rough location it gives. Except for visitors from the EU, the EEA, the UK and Switzerland, it keeps an ID in your browser so it can tell visits apart.",
        },
        {
          text: "If you sign in, we join your earlier visits to weft.sh with your team, so we know which posts and pages bring people to Weft. We remember where you first came from for 90 days. We do not do this for visitors from the EU, the EEA, the UK or Switzerland.",
        },
        {
          text: "What you type into our free tools is not sent to PostHog, except the numbers and choices you enter and, from the vercel.json check, the names of settings Weft does not support. No domain and no file is sent. If you follow somebody's referral link, a cookie remembers their code for 90 days.",
        },
      ],
    },
    {
      id: "use",
      title: "When you use Weft",
      pieces: [
        { text: "We keep:" },
        {
          items: [
            {
              name: "Your GitHub account:",
              rest: " username, account ID, and which organizations you belong to. We do not ask GitHub for your email address.",
            },
            {
              name: "What you connect:",
              rest: " repositories, server addresses, domains, and the keys and tokens Weft needs to work for you. Keys, tokens and environment variables are encrypted.",
            },
            {
              name: "What your apps report:",
              rest: " logs, build output, uptime and performance numbers. Logs can hold whatever your app prints, so avoid printing personal data.",
            },
            { name: "What your team does in Weft:", rest: " such as who deployed or changed a setting." },
            { name: "Alert email addresses", rest: ", if you add them." },
            { name: "Feedback and abuse reports", rest: " you send us." },
          ],
        },
        {
          text: "We also send PostHog the actions a team takes in Weft, under an ID that does not say who the team is. Feedback you send from the dashboard goes to PostHog too.",
        },
        {
          text: "We also send PostHog the log lines of our own service, to find faults. They name your team by that same ID and can hold a project's ID. An error's words in them can still name a project or a GitHub repository. We clean keys, addresses and quoted text out of them first. What we sent up to 25 December 2026 can hold a GitHub username, a project's name or a domain, until PostHog drops it: log lines after 14 days, the rest after 12 months.",
        },
        {
          text: "If you switch it on for one of your servers, we also send PostHog the log lines of Weft's own agent and router on that server, cleaned the same way. Your apps' logs, build output, variables, request paths and visitors' addresses are not among them.",
        },
      ],
    },
    {
      id: "how-long",
      title: "How long we keep it",
      pieces: [
        {
          periods: [
            { name: "Sign-in sessions", period: "12 hours" },
            { name: "App logs", period: "The newest 5,000 lines of each project" },
            { name: "Build output", period: "The newest 50 builds of each project" },
            { name: "Performance numbers", period: "24 hours" },
            { name: "Outage history", period: "30 days" },
            { name: "PostHog data", period: "12 months" },
            { name: "Our own service's log lines there", period: "14 days" },
            { name: "Everything else", period: "Until you delete it, or ask us to" },
          ],
        },
        {
          text: "Deleting a project deletes what we keep for it, except abuse reports, your team's record of who did what, and what PostHog already has. What it stored in your own bucket stays there, because it is yours.",
        },
      ],
    },
    {
      id: "who-else",
      title: "Who else handles it",
      pieces: [
        {
          items: [
            { name: "GitHub", rest: ", to sign you in and read the repositories you choose" },
            { name: "Stripe", rest: ", for payments. We never see your full card number" },
            { name: "PostHog", rest: ", for analytics, in the United States" },
            { name: "Google Web Risk", rest: ", to check app addresses for phishing and malware" },
            { name: "DigitalOcean", rest: ", which hosts Weft, and an email provider, which sends alerts" },
            { name: "The cloud, DNS and storage providers you connect", rest: ", using the keys you give us" },
          ],
        },
        { text: "We also share data when the law requires it." },
      ],
    },
    {
      id: "choices",
      title: "Your choices",
      pieces: [
        {
          text: "You can ask us for a copy of your data, to correct it, or to delete it, including your whole account. Write to support@weft.sh and we will answer within 30 days. You can block PostHog in your browser and everything still works.",
        },
        {
          text: "If this page changes in a way that matters, we will say so here before the change takes effect.",
        },
      ],
    },
  ],
} satisfies Words;
