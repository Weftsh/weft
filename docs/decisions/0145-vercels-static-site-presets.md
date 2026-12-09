# 0145: Vercel's static-site presets

Date: 2026-12-08. Status: accepted.

## Question

Weft knew two static-site generators by name, Gatsby and Create React App. A site built with any other one was taken
for a Vite or Node app, or for nothing. Weft then ran its build script but served the wrong folder, or no folder at
all, where Vercel deploys the same repository with no settings. Examples: Eleventy, Docusaurus, Hexo, Vue CLI, Angular,
VitePress, Storybook. How does Weft find and serve them?

## What Vercel does

`@vercel/frameworks` 3.35.1 lists every preset. It was read from npm, never run. Each preset has:

- detectors: all of `every` must hold, and one of `some`. A package detector is a pattern over package.json's
  dependencies and devDependencies; a path detector is a file in the checkout.
- a build command, used only where package.json has no `build` script. Storybook is the one exception: it sets
  `ignorePackageJsonScript` and always runs `storybook build`.
- an output directory.

`@vercel/fs-detectors` 7.16.1 walks the list in order. It drops any match another match `supersedes` (Ionic React when
the app has Vite), and the first one left wins.

For three presets the output directory is known only once the build has run. `getOutputDirName` in
`@vercel/static-build` finds it:

- Docusaurus: `build`'s only folder, when it holds just one.
- Angular: `dist`'s only folder, and its `browser` folder when it has one.
- Polymer: `build`'s first entry whose name has no dot.

Vercel runs each build command as written (`react-scripts build`, `ng build && scully`), with the project's
`node_modules/.bin` on the build's `PATH`.

## Decision

- Weft knows the JavaScript static-site presets of `@vercel/frameworks` 3.35.1. Gatsby, Hexo, Eleventy, Docusaurus (2
  and 1), Preact, Dojo, Ember, Vue, Scully, Ionic Angular, Angular, Polymer, Svelte, Ionic React and Create React App
  come before Weft's own presets for Vite and the frameworks that build on it. Gridsome, UmiJS, Sapper, Saber, Stencil
  and Brunch come before Vite. VitePress, VuePress, Parcel, Sanity (3 and 2) and Storybook come after Vite. The order
  is Vercel's, so a repository finds the preset it finds on Vercel. Each preset's detectors are Vercel's, including a
  file in the checkout (`.dojorc`, `brunch-config.js`, `sanity.config.*`, `sanity.json`) and Sanity 2's major version
  of `@sanity/cli`.
- A preset's build runs the package.json `build` script when there is one, and the preset's own command otherwise, as
  Vercel writes it. Storybook always runs `storybook build`. Create React App's command is now `react-scripts build`,
  where it was `npx react-scripts build`: the build's `PATH` already holds the project's programs.
- The preset's output directory is served. For Docusaurus, Angular and Polymer, the deploy spec says where in that
  directory to look (`output_within`). Once the build has run, the server settles it into the folder the build left,
  as Vercel's `getOutputDirName` does, and the spec keeps only the settled folder. An `outputDirectory` in
  `vercel.json` or `platform.json` wins, as it does over every preset, and is served as written.
- A `framework` in `vercel.json` may name any of these presets.

## Not yet

- Hugo, Jekyll, Middleman and Zola build with programs that are not Node packages. A server would have to fetch and
  check those programs, as it does Node (decision 0090). Until it does, they are not presets, and a repository that
  uses one names its build command and output directory itself. (Since decision 0157, Hugo and Zola are presets, their
  programs fetched and checked as Node is; since decision 0158, Jekyll and Middleman are presets too, built on Ruby's
  official image.)
- Vercel's default routes for these presets are not applied yet. Vercel applies them where the build output gives no
  routes of its own, for example a single-page app's fallback to `index.html`. That is the next change.
