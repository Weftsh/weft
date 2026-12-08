Feature: Framework detection
  A repository deploys with no deploy config at all: Weft reads package.json and the lockfile, picks the
  package manager and the framework, and builds and serves it with the framework's preset, as Vercel does.
  A vercel.json or Procfile that leaves build settings out gets them from the same preset; what it does
  set always wins.

  Scenario Outline: The framework and package manager come from package.json and the lockfile
    Given a repository whose package.json is
      """
      { "scripts": { "build": "build-it", "start": "start-it" }, "dependencies": { "<dependency>": "1.0.0" } }
      """
    And it has the file "<lockfile>"
    When Weft reads its deploy configuration
    Then the configuration comes from framework detection
    And the framework is "<framework>"
    And the install command is "<install>"
    And the build command is "<build>"
    And <served>

    Examples:
      | dependency             | lockfile          | framework  | install      | build          | served                                    |
      | next                   | pnpm-lock.yaml    | nextjs     | pnpm install | pnpm run build | the app starts with "pnpm exec next start" |
      | astro                  | package-lock.json | astro      | npm install  | npm run build  | the files are served from "dist"          |
      | @sveltejs/adapter-node | yarn.lock         | sveltekit  | yarn install | yarn run build | the app starts with "node build"          |
      | vite                   | bun.lock          | vite       | bun install  | bun run build  | the files are served from "dist"          |
      | express                | package-lock.json | node       | npm install  | npm run build  | the app starts with "npm run start"       |
      | nitropack              | package-lock.json | nitro      | npm install  | npm run build  | the app starts with "node .output/server/index.mjs" |
      | @shopify/remix-oxygen  | pnpm-lock.yaml    | hydrogen   | pnpm install | pnpm run build | the files in "dist/client" are served before the app, which starts with "node .weft/server-host.mjs dist/worker/index.js --oxygen" |
      | @11ty/eleventy         | package-lock.json | eleventy   | npm install  | npm run build  | the files are served from "_site"         |
      | @docusaurus/core       | yarn.lock         | docusaurus-2 | yarn install | yarn run build | the files are served from "build"       |
      | @vue/cli-service       | pnpm-lock.yaml    | vue        | pnpm install | pnpm run build | the files are served from "dist"          |
      | vitepress              | package-lock.json | vitepress  | npm install  | npm run build  | the files are served from "docs/.vitepress/dist" |

  Scenario Outline: A server made for Vercel, with no start script, runs from the entry that imports its framework
    Given a repository whose package.json is
      """
      { "dependencies": { "<dependency>": "1.0.0" } }
      """
    And it has the file "<entry>" importing "<dependency>"
    When Weft reads its deploy configuration
    Then the configuration comes from framework detection
    And the framework is "<framework>"
    And the files in "public" are served before the app, which starts with "node .weft/server-host.mjs <entry>"

    Examples:
      | dependency   | entry         | framework |
      | express      | index.js      | express   |
      | hono         | src/index.ts  | hono      |
      | fastify      | server.mjs    | fastify   |
      | koa          | app.js        | koa       |
      | h3           | src/app.ts    | h3        |
      | elysia       | src/index.ts  | elysia    |
      | @nestjs/core | src/main.ts   | nestjs    |

  Scenario: A server made for Vercel has the files in its public folder served before it
    Given a repository whose package.json is
      """
      { "dependencies": { "express": "5.0.0" } }
      """
    And it has the file "src/index.ts" importing "express"
    And it has the file "public/logo.svg"
    When Weft reads its deploy configuration
    Then the framework is "express"
    And the files in "public" are served before the app, which starts with "node .weft/server-host.mjs src/index.ts"

  Scenario: A plain Node server with no start script runs from its server file, as on Vercel
    Given a repository whose package.json is
      """
      { "name": "api" }
      """
    And it has the file "server.js"
    When Weft reads its deploy configuration
    Then the framework is "node"
    And the files in "public" are served before the app, which starts with "node .weft/server-host.mjs server.js"

  Scenario: A server made for Vercel that asks for Bun runs on Bun, installed by its own package manager
    Given a repository whose package.json is
      """
      { "dependencies": { "elysia": "1.0.0" } }
      """
    And it has the file "src/index.ts" importing "elysia"
    And its vercel.json is
      """
      { "bunVersion": "1.x" }
      """
    When Weft reads its deploy configuration
    Then the files in "public" are served before the app, which starts with "bun .weft/server-host.mjs src/index.ts"
    And the install command is "npm install"
    And it runs on Bun, fetched beside its package manager
    And there are no warnings

  Scenario: engines.node keeps a server on Node whatever bunVersion says, as on Vercel
    Given a repository whose package.json is
      """
      { "dependencies": { "express": "5.0.0" }, "engines": { "node": "22.x" } }
      """
    And it has the file "index.js" importing "express"
    And its vercel.json is
      """
      { "bunVersion": "1.x" }
      """
    When Weft reads its deploy configuration
    Then the files in "public" are served before the app, which starts with "node .weft/server-host.mjs index.js"
    And there is a warning about "bunVersion" saying "names Node, so the app runs on Node"

  Scenario: A Nitro server that asks for Bun runs the server it builds on Bun, as on Vercel
    Given a repository whose package.json is
      """
      { "scripts": { "build": "nitro build" }, "devDependencies": { "nitropack": "2.14.0" } }
      """
    And its vercel.json is
      """
      { "bunVersion": "1.x" }
      """
    When Weft reads its deploy configuration
    Then the framework is "nitro"
    And the build command is "npm run build"
    And the app starts with "bun .output/server/index.mjs"
    And it runs on Bun, fetched beside its package manager
    And there are no warnings

  Scenario: An app in a folder of a workspace builds with the workspace's package manager
    Given a repository whose package.json is
      """
      { "private": true, "packageManager": "pnpm@9.15.0" }
      """
    And it has the file "pnpm-lock.yaml"
    And its folder "apps/web" holds the package.json
      """
      { "scripts": { "build": "next build", "start": "next start" }, "dependencies": { "next": "15.0.0" } }
      """
    When Weft reads the deploy configuration of its folder "apps/web"
    Then the configuration comes from framework detection
    And the framework is "nextjs"
    And the install command is "pnpm install"
    And the build command is "pnpm run build"
    And it asks for pnpm 9.15.0

  Scenario: What vercel.json sets wins, and the framework fills in the rest
    Given a repository whose vercel.json is
      """
      { "outputDirectory": "public", "rewrites": [{ "source": "/(.*)", "destination": "/index.html" }] }
      """
    And its package.json is
      """
      { "scripts": { "build": "astro build" }, "devDependencies": { "astro": "5.0.0" } }
      """
    When Weft reads its deploy configuration
    Then the configuration comes from vercel.json
    And the framework is "astro"
    And the build command is "npm run build"
    And the files are served from "public"

  Scenario: vercel.json's framework picks the preset, whatever package.json suggests
    Given a repository whose vercel.json is
      """
      { "framework": "create-react-app" }
      """
    And its package.json is
      """
      { "dependencies": { "vite": "6.0.0" } }
      """
    When Weft reads its deploy configuration
    Then the framework is "create-react-app"
    And the build command is "react-scripts build"
    And the files are served from "build"

  Scenario: A Procfile keeps its processes, and package.json gives the install and build
    Given a repository whose Procfile is
      """
      web: node server.js
      """
    And its package.json is
      """
      { "scripts": { "build": "tsc" }, "packageManager": "pnpm@10.28.0" }
      """
    When Weft reads its deploy configuration
    Then the configuration comes from the Procfile
    And the install command is "pnpm install"
    And the build command is "pnpm run build"
    And the app starts with "node server.js"

  Scenario: SvelteKit's adapter-auto is served from the Vercel adapter's output it builds, as on Vercel
    Given a repository whose package.json is
      """
      { "devDependencies": { "@sveltejs/kit": "2.0.0", "@sveltejs/adapter-auto": "3.0.0" } }
      """
    When Weft reads its deploy configuration
    Then the framework is "sveltekit"
    And the files are served from ".vercel/output/static"
    And there are no warnings

  Scenario: A Nitro app runs its own server: its build sees Vercel's variables but VERCEL and VERCEL_ENV
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Nitro app with no deploy config
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/built" with "node-server, built for production in CI"
    And the router on that server answers "shop.weft.test/pricing" with "Nitro at /pricing"

  Scenario: A Node server with no deploy config is built and runs with its start script
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Node server with no deploy config that answers "Hello from Node"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/hi" with "Hello from Node at /hi"

  Scenario: A server made for Vercel has the public folder its build writes served before it, as on Vercel
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop, made for Vercel, runs Express from index.js, whose build writes its public folder
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/logo.txt" with "a file the build wrote"
    And the router on that server answers "shop.weft.test/hi" with "Hello from Express at /hi"

  Scenario Outline: A server made for Vercel runs on Weft however it hands over its app
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop, made for Vercel, runs <framework> from <entry>, which <shape>
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/hi" with "Hello from <framework> at /hi"
    And the router on that server answers "shop.weft.test/logo.txt" with "a file from public"

    Examples:
      | framework | entry         | shape                           |
      | Express   | index.js      | exports its app                 |
      | Hono      | src/index.mjs | exports an app with a fetch     |
      | Express   | server.js     | listens on port 3000 of its own |

  Scenario: A Hydrogen storefront serves its client files, then its Oxygen worker with no cache and Shopify's demo store, as on Vercel
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Hydrogen storefront whose worker opens a cache
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/products" with "Storefront of mock.shop at /products in production, with no cache"
    And the router on that server answers "shop.weft.test/build/entry.js" with "client code"

  Scenario: A Hydrogen storefront reads from the store its project names
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And I ran `weft env set shop PUBLIC_STORE_DOMAIN shop.example.com`
    And the repository acme/shop is a Hydrogen storefront whose worker opens a cache
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "Storefront of shop.example.com at / in production, with no cache"

  Scenario: A Next.js app with no deploy config is built with `next build` and served by `next start`
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Next.js app with no deploy config
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/pricing" with "Next.js build b1 at /pricing"

  Scenario: A static site's build is served from its framework's output directory
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an Astro site whose vercel.json sets only its install command
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "<h1>Built by the Astro preset</h1>"

  Scenario: An Angular app is served from the browser folder its build leaves, as on Vercel
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an Angular app whose build leaves its site in "dist/shop/browser"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "<h1>Angular's browser build</h1>"

  Scenario: A Storybook is built with `storybook build` whatever its build script says, as on Vercel
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Storybook whose build script builds something else
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "<h1>Storybook</h1>"

  Scenario: A single-page app answers every path with its page, as on Vercel, and a missing script stays not found
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Create React App whose build leaves its page and one script
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/settings/profile" with "<h1>React app</h1>"
    And the router's answer to "shop.weft.test/settings/profile" has "cache-control" set to "s-maxage=0"
    And the router's answer to "shop.weft.test/static/js/main.js" has "cache-control" set to "s-maxage=31536000, immutable"
    And the router on that server answers "shop.weft.test/static/js/gone.js" with status 404

  Scenario: A Gatsby site is built as Vercel builds it: its redirects, its 404, its pages rendered on request and its Functions
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Gatsby site with its own onPostBuild, a page rendered on request, a Function and a redirect
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "<h1>Gatsby home</h1>"
    And the router on that server redirects "shop.weft.test/about" to "/about/" with status 308
    And the router on that server answers "shop.weft.test/about/" with "<h1>About</h1>"
    And the router on that server redirects "shop.weft.test/old/" to "/new/" with status 308
    And the router on that server answers "shop.weft.test/own.txt" with "the site's own onPostBuild"
    And the router on that server answers "shop.weft.test/ssr/" with "Rendered ssr from the datastore's copy"
    And the router's answer to "shop.weft.test/ssr/" has "x-rendered-by" set to "gatsby"
    And the router on that server answers "shop.weft.test/page-data/ssr/page-data.json" with the page data of "ssr" and its ETag
    And the router on that server answers "shop.weft.test/api/hello/" with "Hello from a Gatsby Function"
    And the router on that server answers "shop.weft.test/missing/" with status 404 and "<h1>Gatsby's 404</h1>"
