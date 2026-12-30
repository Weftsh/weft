// The web packages' lint (decision 0128): ESLint's and typescript-eslint's recommended rules everywhere, Astro's in
// the marketing site, and React's hooks rules, the React Compiler's among them, where React draws: the dashboard and
// its controls. What a build or a tool writes is left out, as each package's .gitignore leaves it out of git.

import js from "@eslint/js";
import astro from "eslint-plugin-astro";
import hooks from "eslint-plugin-react-hooks";
import { defineConfig } from "eslint/config";
import globals from "globals";
import tseslint from "typescript-eslint";

/** A class wherever it is written, in a string or a template, that `selector` (what stands around it) holds. */
const written = (selector, className) =>
  ["Literal[value=", "TemplateElement[value.raw="].map((text) => `${selector}${text}/${className}/]`);

// `overflow-wrap: anywhere` stands on the page's body (dashboard/app/globals.css). A `break-words` below it switched it
// off again: the name of a variable took Vercel's import 187 pixels past a phone's edge, and a branch was cut off.
const KEEPS_WRAPPING = written("", "(^|[\\s:])break-words(\\s|$)").map((selector) => ({
  selector,
  message:
    "This switches off the page's `overflow-wrap: anywhere` (dashboard/app/globals.css) for all that stands in it: a flex or grid column is as wide as its longest word again. Leave it out. Only a narrow column that splits our own words takes `wrap-break-word`.",
}));

// `<div className="shrink-0">` held "Put Cloudflare in front": refused, it was as wide as the refusal's whole sentence,
// and the sentence beside it, which may break anywhere, was left one letter wide. An icon, a time or a button may stay.
const LEAVES_ROOM = written(
  "JSXOpeningElement[name.name='div'] > JSXAttribute[name.name='className'] ",
  "(^|[\\s:])shrink-0(\\s|$)",
).map((selector) => ({
  selector,
  message:
    "This is as wide as all it may come to hold, such as why an action was refused, and squeezes the text beside it to one letter a line. Give it a share of the row instead, as Setting does: `sm:grid-cols-[1fr_fit-content(50%)]`.",
}));

// Servers, Metrics and the tokens each read themselves again with `setInterval(reload, ...)`: an answer slower than the
// timer was dropped for the next, and "Loading…" stood there for good. Projects and a project's deployments set one
// after each answer, and one refused read, as while the control plane was deployed, was the last.
const READS_ON_ITS_OWN = ["callee.name", "callee.property.name"].map((called) => ({
  selector: `CallExpression[${called}=/^set(Timeout|Interval)$/] Identifier[name=/reload/i]`,
  message:
    "A timer on `reload` drops a late answer or stops after a refusal. Give `useOperation` the wait as its third argument: a number, or a function of the last answer.",
}));

// `<Button aria-label="Save build settings">{pending ? "Saving…" : "Save"}</Button>`: who speaks the word they see,
// "Saving…", cannot find the button by it. Thirteen buttons were written so (issues 814, 816), one of them through a
// Setting's `change`: `{ words: kept ? "Change bucket" : "Choose a bucket", name: "Choose where…" }`. Words held in a
// variable are not seen here.
const ONE_NAME =
  "JSXElement[openingElement.name.name='Button']:has(> JSXOpeningElement:has(> JSXAttribute[name.name='aria-label']:not(:has(ConditionalExpression))))";
const PICKS_WORDS = `ConditionalExpression:matches(${["consequent", "alternate"]
  .flatMap((branch) => [`[${branch}.value=/\\S/]`, `[${branch}.type='TemplateLiteral']`])
  .join(", ")})`;
const NAMED_BY_ITS_WORDS = [ONE_NAME, `${ONE_NAME} :matches(JSXElement, JSXFragment)`]
  .flatMap((around) => ["", " > ArrowFunctionExpression"].map((state) => `${around} > JSXExpressionContainer${state}`))
  .concat(
    "JSXAttribute[name.name='change'] ObjectExpression:has(> Property[key.name='name']:not(:has(ConditionalExpression))) > Property[key.name='words']",
  )
  .map((written) => ({
    selector: `${written} > ${PICKS_WORDS}`,
    message:
      'This button\'s words change and its name does not: nobody can press it by the word they see. Pick the `aria-label` (in a Setting\'s `change`, the `name`) by the same condition, each with its own words first: `pending ? "Saving… build settings" : "Save build settings"`.',
  }));

// `clock.runFor` fires every timer in turn and waits a few real milliseconds after each. Two steps passed three minutes of
// it each, with a row on the page that counts seconds for every server earlier scenarios had left: 13 of the 21 seconds
// that scenario took, and past its 30 on a busy runner (issue 733).
const PASSES_MINUTES = ["Literal[value>=60000]", "Identifier[name=/MINUTE/]"].map((long) => ({
  selector: `CallExpression[callee.property.name='runFor'] ${long}`,
  message:
    "Minutes of `runFor` take as long as the page has timers, those of rows that earlier scenarios left among them. Pass them with `minutesPass` (dashboard/tests/page-clock.ts).",
}));

// "I pause the logs" installed the page's stand-in clock after the click. The page's timer had begun by then and was the
// browser's own, so the 20 seconds "however long the page waits" passed were none to it, and the scenario went green
// with a page that never paused (issue 849).
const CLOCK_TOO_LATE = {
  selector:
    "CallExpression[callee.name=/^(When|Then)$/] CallExpression[callee.property.name='install'][callee.object.property.name='clock']",
  message:
    'Timers the page began before this do not follow the clock, and what they do is never seen. Install it before the page is opened, with the step "the page\'s timers run as the scenario says".',
};

// "opened on a phone, the open tab is in view" reloaded a page that an earlier step had scrolled. Chrome put the old
// position back once the tab had been brought into view, and the step failed with the page right (issue 1052).
const LOOKS_AFTER_RELOAD = {
  selector:
    "BlockStatement > :statement:has(CallExpression[callee.property.name='reload']) ~ :statement CallExpression[callee.property.name='toBeInViewport']",
  message:
    "A reload may put the old scroll position back, and what stands at the page's top is then out of view with nothing wrong. Open the page anew: `await page.goto(page.url())`.",
};

// The guardrails opened each tab of a project and waited until nothing was busy. The page's file says nothing of that, so
// a look before React had started found an empty page: no button to check, and on a tab with none that must be there,
// nothing said so (issue 2302). "The page does not show that token" passed on an empty page the same way.
// A wait until something is busy, `toHaveCount(1)` or `not.toHaveCount(0)`, holds on no empty page and is left alone.
const LOOKS_BEFORE_DRAWN = ["Literal[value=/aria-busy/]", "TemplateElement[value.raw=/aria-busy/]"].map((busy) => ({
  selector: `ExpressionStatement[expression.argument.callee.property.name=/^(goto|reload)$/] + :matches(ExpressionStatement, ReturnStatement):has(CallExpression[callee.property.name='toHaveCount'][arguments.0.value=0]:not([callee.object.property.name='not'])) ${busy}`,
  message:
    "Nothing is busy on a page that React has not started on yet, so this may look at an empty one. Wait with `drawn(page)` (dashboard/tests/steps/fixtures.ts), or first for something that only the drawn page has.",
}));

// The Edit form of a variable ticked its boxes from an answer kept from an earlier visit, and Save, which writes the whole
// variable, took production's value away again after somebody had set it (decision 0263). Two forms were found so after
// the others had each been put inside a wrapper that knew: a form now names the read it starts from in its own file.
// State counts as a form's where the file calls the API with something.
const STARTS_FROM = [
  " JSXAttribute[name.name=/^default(Value|Checked)$/] > JSXExpressionContainer > :not(Literal):not(Identifier[name=/^[A-Z_]+$/])",
  ":has(CallExpression[callee.name='call']) CallExpression[callee.name='useState'] > MemberExpression",
  ":has(CallExpression[callee.name='call']) CallExpression[callee.name='useState'] CallExpression[arguments.length>0]",
].map((filled) => ({
  selector: `Program:not(:has(ImportSpecifier[imported.name='startsFrom']))${filled}`,
  message:
    'A form filled from an answer kept from an earlier visit writes back, as it is saved, what somebody changed since. Name the read it starts from: `export const Limit = startsFrom("firewall.show", LimitForm)`, from ./current.tsx.',
}));

// "Moving shop from srv_1 to srv_2. shop-db stays on srv_1 ... Point shop.example's A record at 203.0.113.2.": all a drain
// left to do by hand stood in one paragraph, ten lines of it on a phone, with the record to change at its end. So did what
// a removed server, a deleted project and two builds that failed for different reasons left (pull requests 528, 2309 and
// 2335), while the CLI gives each a line. A sentence in a template, `${done} ${left}`, is not seen here.
const NOT_CLASSES_OR_KEYS = ":not(JSXAttribute[name.name=/^(key|className)$/] *)";
// One for each of several things, however many there are: `domains.map(...)` or `[said, ...changes]`, a `filter` or two
// before the `join` or none.
const FOR_EACH = [0, 1, 2, 3]
  .map((calls) => `callee.object${".callee.object".repeat(calls)}`)
  .flatMap((what) => [
    `[${what}.callee.property.name=/^(map|flatMap|concat|from)$/]`,
    `[${what}.type='ArrayExpression']:has(ArrayExpression > SpreadElement > :not(ConditionalExpression))`,
  ])
  .join(", ");
const RUNS_TOGETHER = [
  [`:matches(${FOR_EACH})`, "/^\\.? ?$/"],
  // The same, held under a name first.
  ["[callee.object.type='Identifier']", "/^\\.? $/"],
].flatMap(([several, glue]) =>
  ["value", "quasis.0.value.raw"].map((text) => ({
    selector: `CallExpression[callee.property.name='join'][arguments.0.${text}=${glue}]${several}${NOT_CLASSES_OR_KEYS}`,
    message:
      'This runs what is said of each of several things together in one paragraph, and what a person has to do is missed in it. Give each a line of its own, as the CLI does: `.join("\\n")`. `Notice` draws the line breaks; another element needs `whitespace-pre-line`. For what is no sentence, such as a command, say so: `// eslint-disable-next-line no-restricted-syntax -- <what it is>`.',
  })),
);

export default defineConfig(
  {
    ignores: [
      "**/node_modules/",
      "**/test-results/",
      "**/playwright-report/",
      "site/dist/",
      "site/.astro/",
      "dashboard/out/",
      "dashboard/.next/",
      "dashboard/.features-gen/",
      "site/.features-gen/",
      "dashboard/next-env.d.ts",
      "app-sdk/types/",
    ],
  },
  js.configs.recommended,
  tseslint.configs.recommended,
  astro.configs["flat/recommended"],
  {
    files: ["dashboard/**/*.tsx", "ui/**/*.tsx"],
    plugins: { "react-hooks": hooks },
    rules: hooks.configs.recommended.rules,
  },
  {
    // A shared control's own classes and its page's, joined as they are, are decided between by the stylesheet's order:
    // the repository picker's rows were centred twice over it.
    files: ["ui/src/**/*.tsx"],
    rules: {
      "no-restricted-syntax": [
        "error",
        ...["CallExpression[callee.name='cx']", "TemplateLiteral", "BinaryExpression[operator='+']"].map((join) => ({
          selector: `${join} Identifier[name=/^className$/]`,
          message:
            "The page's className joined to the control's own classes may lose to them. Write dressed(own(\"own:h-10 own:px-4\"), className), from ./cx.ts.",
        })),
        ...KEEPS_WRAPPING,
        ...NAMED_BY_ITS_WORDS,
      ],
    },
  },
  {
    // `<main>` had `overflow-x-clip`: a long word in an error pushed Servers 1,180 pixels past a phone's edge and took
    // "Add a server" with it, while "nothing scrolls sideways on a phone" passed, as nothing can scroll there.
    files: ["dashboard/**/*.tsx"],
    rules: {
      "no-restricted-syntax": [
        "error",
        ...written(
          "JSXOpeningElement[name.name=/^(main|body|html)$/] > JSXAttribute[name.name='className'] ",
          "\\boverflow-(x-)?(clip|hidden)\\b",
        ).map((selector) => ({
          selector,
          message:
            "This hides from the scenarios what is too wide for the page, and nobody can scroll to it. Make the content fit instead: let it wrap, or scroll inside its own box.",
        })),
        ...KEEPS_WRAPPING,
        ...LEAVES_ROOM,
        ...NAMED_BY_ITS_WORDS,
        ...READS_ON_ITS_OWN,
        ...STARTS_FROM,
        ...RUNS_TOGETHER,
      ],
    },
  },
  {
    // The same rule for these files again would replace the one above, so this is for those it does not reach.
    files: ["dashboard/src/**/*.ts"],
    rules: { "no-restricted-syntax": ["error", ...READS_ON_ITS_OWN, ...RUNS_TOGETHER] },
  },
  {
    files: ["dashboard/tests/**/*.ts"],
    rules: {
      "no-restricted-syntax": ["error", ...PASSES_MINUTES, CLOCK_TOO_LATE, LOOKS_AFTER_RELOAD, ...LOOKS_BEFORE_DRAWN],
    },
  },
  {
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
    rules: {
      // A step's or a callback's argument it has no use for is named with a leading `_`: Cucumber's expressions and
      // the callers' signatures fix where it stands.
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_", varsIgnorePattern: "^_" }],
      // A Playwright step that takes arguments takes its fixtures first, as `{}` when it needs none.
      "no-empty-pattern": ["error", { allowObjectPatternsAsParameters: true }],
    },
  },
);
