// The web packages' lint (decision 0128): ESLint's and typescript-eslint's recommended rules everywhere, Astro's in
// the marketing site, and React's hooks rules, the React Compiler's among them, where React draws: the dashboard and
// its controls. What a build or a tool writes is left out, as each package's .gitignore leaves it out of git.

import js from "@eslint/js";
import astro from "eslint-plugin-astro";
import hooks from "eslint-plugin-react-hooks";
import { defineConfig } from "eslint/config";
import globals from "globals";
import tseslint from "typescript-eslint";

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
