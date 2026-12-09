# 0158: Jekyll and Middleman, built on Ruby's own image

Date: 2026-12-09. Status: accepted.

## Question

Decisions 0145 and 0157 left Jekyll and Middleman out of the presets: they build with Ruby and the gems a `Gemfile`
names, many of which compile native code as they install, and a server has neither Ruby nor a compiler. A Jekyll or
Middleman site that deploys on Vercel with no settings was served on Weft as the files of its repository, which is no
site. Where does a build get Ruby, Bundler and a compiler, at which version, and how does a server know they are what
their publishers published?

## What Vercel does

Read from the published `@vercel/frameworks` 3.35.1 and `@vercel/static-build` 34.0.0 (read, never run):

- Its Jekyll preset is a repository with a `_config.yml`; it installs with `bundle install`, builds with
  `jekyll build`, and serves `_site`, or the folder the config's `destination` names. Its Middleman preset is a
  `config.rb`; it installs with `bundle install`, builds with `bundle exec middleman build`, and serves `build`. They
  come in its list after Hugo (Jekyll) and after Brunch (Middleman), before Zola.
- A build with a `Gemfile` runs `bundle install` with the gems kept in the project (`BUNDLE_PATH=vendor/bundle`,
  `BUNDLE_BIN=vendor/bin`, `BUNDLE_CACHE_PATH=vendor/cache`, `BUNDLE_RETRY=5`, and shared gems, the root warning and
  the version check off), then the package manager's install too when there is a `package.json`. Its commands find
  the gems' programs: `vendor/bin` and the gems' own `bin` go first on `PATH`, with `GEM_HOME` the gems' folder.
- Both presets keep `vendor/bin`, `vendor/cache` and `vendor/bundle` between builds (their `cachePattern`).
- Ruby, Bundler and a compiler are in its build image: Ruby 3.3 on its current image.

## Decision

- **Jekyll and Middleman are presets**, detected as Vercel detects them, in its order, with or without a
  `package.json`, building into `_site` (or `destination`) and `build`. A `Gemfile` makes the install
  `bundle install`, followed by the package manager's install when there is a `package.json`.
- **Their build runs on Ruby's official image**, `ruby:3.3.14-bookworm` from Docker Hub, named by its digest so a
  server builds on exactly the bytes Weft chose (decision 0090 checks Node by its sums; an image is checked by its
  digest as buildah pulls it). The agent pulls it once per server with buildah, as it pulls the browser for smoke tests
  (decision 0084), and keeps its filesystem. Each command of such a build runs in a container whose whole system is that
  filesystem, read-only, in place of the server's: it sees Ruby, Bundler, a compiler and Debian's libraries, and of the
  server only its own checkout at `/weft/build`, its home, the build's Node toolchain when there is a `package.json`,
  and the resolver, read-only, as every build has it. The certificate files the agent's settings name are shown to it
  read-only at `/weft/certificates`, and `SSL_CERT_FILE` and `NODE_EXTRA_CA_CERTS` name them there: the image's own
  folders on the way to the server's path may shut out the build's user (Ruby's image keeps `/root` to root alone). The image's
  own variables (`LANG`, `RUBY_VERSION`) reach the commands, with Vercel's `BUNDLE_*` settings and `GEM_HOME` over
  them, and `BUNDLE_APP_CONFIG` the project's own `.bundle`, Bundler's default, which Ruby's image moves elsewhere. The
  build command and the release command find the gems' programs, `vendor/bin` and the gems' own `bin`, after the
  dependencies' `node_modules/.bin`, as Vercel's build finds them; the install finds neither, as on Vercel. `PATH` is
  otherwise the standard one, which holds Ruby's. A server names another image with `WEFT_RUBY_IMAGE` (a mirror, or a
  newer Ruby), which it pulls as it would Weft's, and builds no such site when it is set empty.
- **The agent offers Ruby's system only where its builds run in containers and buildah is installed**, and says at its
  start which image it builds such sites on, or why it cannot. The image is pulled once, into its data directory, kept
  by the image's name, and a build says whether it was pulled or kept.
- **What the install writes stays in the project**, in `vendor/`, and is kept between builds as Vercel keeps it
  (decision 0155), so a second build installs nothing new.
- **A server that cannot have the image fails the build, saying why**, never building with something else.

## Why not Ruby from the server's packages

Installing `ruby-full` and `build-essential` on every server would put a compiler and some 300 MB of packages on
servers that never build a Ruby site, at whatever version its system ships (3.1 on Debian 12, 3.3 on Ubuntu 24.04,
others on 26.04), and would make an install over SSH slower for everyone (decision 0123's two minutes). An image is
fetched only by a server that builds such a site, is the same Ruby on every system, and is held apart from the server
as every build is.

## Consequences

A server that builds a Jekyll or Middleman site reaches Docker Hub (`registry-1.docker.io`, `auth.docker.io` and the
host it sends layers to) once, for about 390 MB, and keeps the image's filesystem (about 1 GB) in its data directory.
Docker Hub limits anonymous pulls to 100 per six hours from one address; a server pulls the image once. A Ruby other
than 3.3 is a different image, named with `WEFT_RUBY_IMAGE`; a `.ruby-version` in the repository is not read yet.

## How it was checked

The presets were held, case by case, to Vercel's (`crates/adapters/frameworks/src/ruby_tests.rs`): its order against
Hugo, Brunch and Zola, the install with and without a `Gemfile` and a `package.json`, and the folders Jekyll's
`destination` may and may not name. A runc test builds on a system's filesystem and finds, inside the container, its
Ruby, the checkout at `/weft/build`, the gems' programs, the build's Node and Bundler's settings, and none of the server's
own folders (`builds_image_tests.rs`). The scenarios in `specs/features/ruby-sites.feature` deploy a Jekyll site whose
`jekyll` builds only with Vercel's settings for Bundler, pull the system once and keep it, and fail a build on a server
that cannot build images, saying why. By hand (`docs/e2e.md`, flow 137), a real Jekyll 4 site and a real Middleman 4
site built on the pinned image, their gems' native code compiled by its compiler, and were served; a second build
installed no gem; and a build there saw none of the server but its own checkout and home. That run found the
certificates a build could not reach under the image's `/root`, which `/weft/certificates` answers.
