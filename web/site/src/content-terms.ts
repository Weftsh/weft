// What /terms says, the text Lundin agreed to in #2126: a change to it is theirs to agree to, and changes `updated`.
// What it says the plan costs is held to /pricing by specs/features/site/pages.feature.

import type { Words } from "./content-privacy";

export const TERMS_PAGE = {
  path: "/terms",
  title: "Terms: what you agree to when you use Weft · Weft",
  description:
    "The terms for weft.sh and the hosted Weft: what stays yours, what you may not do, what the plan costs, how to cancel, and when you get your money back.",
} as const;

export const TERMS: Words = {
  headline: "Terms",
  updated: "29 December 2026",
  lead: [
    "These are the terms for weft.sh and the hosted Weft at app.weft.sh, which AdminRemix LLC runs. Questions: support@weft.sh.",
    "By using the hosted Weft you agree to them. If you use it for a company, you agree for that company. You must be 18 or older. You may not use the hosted Weft where the sanctions of the United States forbid it.",
    "If you run Weft yourself, these terms do not cover that. The software's license does: https://github.com/weftsh/weft/blob/main/LICENSE.md",
  ],
  short: {
    id: "in-short",
    title: "In short",
    lines: [
      "You bring the servers and the storage. They stay yours, and so does everything on them.",
      "The hosted Weft costs $5 a month with 2 servers, and $3 a month for each server more. You can cancel whenever you like.",
      "Do not use it to harm people. We take down apps that do.",
    ],
  },
  parts: [
    {
      id: "account",
      title: "Your account",
      pieces: [
        {
          text: "You sign in with GitHub. Keep that account safe: what is done with it in Weft counts as done by you.",
        },
        {
          text: "A team shares its projects, servers and plan. Whoever you add to your team can act for it. So can a program or an AI agent you let in or give a token to, as far as you allowed it. You can take that back at any time.",
        },
      ],
    },
    {
      id: "servers",
      title: "Your servers and your apps",
      pieces: [
        {
          text: "Weft installs its software on the servers you connect and runs your builds and apps there. Connect only servers and accounts you may use this way.",
        },
        {
          text: "Your cloud provider bills you for the servers, directly and at its own price. That includes servers Weft makes in your account because you asked it to or switched on autoscaling.",
        },
        {
          text: "Your code, your apps and your data stay yours. You let us handle them only as far as running Weft for you needs it. What we keep, and for how long, is on https://weft.sh/privacy.",
        },
        {
          text: "You are responsible for what your apps do, for the data in them, and for backups of what you cannot lose.",
        },
      ],
    },
    {
      id: "not-do",
      title: "What you may not do",
      pieces: [
        { text: "Do not use Weft to:" },
        {
          items: [
            { rest: "run phishing, malware, spam or fraud" },
            { rest: "break the law or somebody else's rights" },
            { rest: "get into systems or data that are not yours, or attack anybody's service" },
            { rest: "get around Weft's limits, or put its service at risk for others" },
          ],
        },
        {
          text: "Anyone can report an app at https://app.weft.sh/report. We can take an app down when it breaks these rules, or when Google lists its address as dangerous. It then stops being served and cannot be deployed. We delete nothing, and your team sees when and why. If you think we got it wrong, write to support@weft.sh.",
        },
      ],
    },
    {
      id: "paying",
      title: "Paying",
      pieces: [
        {
          text: "With up to 2 servers you need no card until your first app is live. An app is live once it is built and running at any address, also one Weft gives it, and a preview counts. After that, deploying again needs the plan, also for a new version of the same app. Connecting a third server needs it at any time. The plan is $5 a month with 2 servers, and $3 a month for each server more. Servers you add or remove during a month are counted for the time they were connected.",
        },
        {
          text: "Stripe takes the payment. We never see your full card number. You can change your card, read your invoices and cancel from the Plan tab of your team.",
        },
        {
          text: "If you cancel, the plan runs to the end of the month you paid for. If a payment fails, Stripe tries again, and we show it in Weft. Without a plan, you cannot deploy anew or add servers. What already runs on your servers keeps running.",
        },
        {
          text: "If a team you referred pays, you get a credit towards your own plan: what their first paid invoice came to, up to $5.",
        },
        {
          text: "In the first 14 days of a new account you can have your money back: write to support@weft.sh within those 14 days and we refund what you paid us for Weft. After that we give no refunds. What your cloud provider billed you is between you and them.",
        },
        {
          text: "If a price changes, we say so on this page and by email to paying customers at least 30 days before it counts for you.",
        },
      ],
    },
    {
      id: "not-work",
      title: "When something does not work",
      pieces: [
        {
          text: 'The hosted Weft is given "as is" and "as available". As far as the law allows, we make no other promise about it, spoken or implied, and we do not promise that it is always up or free of faults.',
        },
        {
          text: "As far as the law allows, the most AdminRemix LLC owes you for everything to do with Weft is what you paid us for it in the 12 months before. We are not liable for lost profits, lost business or lost data, or for harm that only follows from another harm.",
        },
      ],
    },
    {
      id: "ending",
      title: "Ending",
      pieces: [
        {
          text: "You can stop whenever you like: cancel your plan, disconnect your servers, and ask us to delete your account at support@weft.sh. Your apps and files stay on your servers and in your own storage.",
        },
        {
          text: "We can close your account at once if you break these terms. For any other reason we tell you at least 30 days before.",
        },
      ],
    },
    {
      id: "changes",
      title: "Changes to these terms",
      pieces: [
        {
          text: "We can change these terms. We put the new ones on this page and email paying customers at least 30 days before they count. If you go on using the hosted Weft after that, you agree to them.",
        },
      ],
    },
    {
      id: "law",
      title: "The law that applies",
      pieces: [
        {
          text: "The law of the State of Texas, United States, applies, and disputes go to the state or federal courts in Texas. If the law where you live gives you rights that no agreement can take away, you keep them.",
        },
      ],
    },
  ],
};
