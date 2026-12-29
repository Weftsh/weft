// What /support says, the text Lundin agreed to in #2126: a change to it is theirs to agree to.

import type { Words } from "./content-privacy";

export const SUPPORT_PAGE = {
  path: "/support",
  title: "Support: where to write when you need help · Weft",
  description:
    "Where to get help with Weft: the address a person reads, what to send with your question, and where to report a bug, a harmful app or a security problem.",
} as const;

export const SUPPORT: Words = {
  headline: "Support",
  lead: ["Write to support@weft.sh. A person reads it."],
  parts: [
    {
      id: "helps",
      title: "What helps us help you",
      pieces: [
        {
          items: [
            { rest: "The name of your team and of the project" },
            { rest: "What you did, what you expected, and what happened instead" },
            { rest: "The deployment it was about, and when" },
          ],
        },
        { text: "Never send us a password, a key, a token or the value of a variable." },
      ],
    },
    {
      id: "first",
      title: "Look here first",
      pieces: [
        {
          items: [
            { rest: "Setting up and everyday use: https://weft.sh/docs" },
            { rest: "Your plan, card and invoices: the Plan tab of your team" },
            { rest: "Your data, a copy of it or having it deleted: https://weft.sh/privacy" },
          ],
        },
      ],
    },
    {
      id: "else",
      title: "Where else to write",
      pieces: [
        {
          items: [
            { name: "You found a bug:", rest: " open an issue at https://github.com/weftsh/weft/issues" },
            {
              name: "You have a question or an idea, or run Weft yourself:",
              rest: " ask at https://github.com/weftsh/weft/discussions",
            },
            { name: "An app on Weft does harm:", rest: " report it at https://app.weft.sh/report" },
            {
              name: "You found a security problem:",
              rest: " write to support@weft.sh, and please do not open a public issue",
            },
          ],
        },
      ],
    },
  ],
};
