# 137. Jekyll and Middleman

A Jekyll or Middleman site builds on Ruby's official image, pinned by its digest (decision 0158). The agent pulls it
once with buildah into its data directory and keeps its filesystem; each command of such a build runs in a container
whose root is that filesystem, read-only. The image and the gems come from Docker Hub and rubygems.org through this
sandbox's proxy, as a server reaches them.

```sh
# acme/vjekyll: Gemfile (gem "jekyll", "~> 4.3"), _config.yml (destination: out), _layouts/default.html, index.md
# acme/vmiddle: Gemfile (gem "middleman", "~> 4.5"), config.rb, source/index.html.erb
grep "Ruby's system" $WEFT_E2E/agent-a.log       # Jekyll and Middleman sites build on Ruby's system image="docker.io/..."
$W projects create vjekyll --repo acme/vjekyll && $W deploy vjekyll
$W deployments list vjekyll && $W deployments logs vjekyll <rev> && r vjekyll.weft.localhost /
$W deploy vjekyll                                # again: the image kept, no gem installed
$W projects create vmiddle --repo acme/vmiddle && $W deploy vmiddle && r vmiddle.weft.localhost /
$W deploy vjekyll --branch probe                 # a buildCommand that prints what the build sees
```

Last run 9 December 2026. The first deploy pulled the image ("Ruby's system, docker.io/library/ruby:3.3.14-bookworm,
pulled") and ran `bundle install`, which failed: "Could not verify the SSL certificate for https://rubygems.org/...".
The agent's settings name this sandbox's proxy certificates in `/root/.ccr`, and the image keeps `/root` to root alone
(0700), so the build, run as nobody, could not reach the file shown to it at the server's path. A build on a system is
now shown each certificate file at `/weft/certificates/<n>.pem`, and `SSL_CERT_FILE` and `NODE_EXTRA_CA_CERTS` name it
there. Then: "kept on this server", `bundle install` installed 36 gems in 20 s, compiling bigdecimal, eventmachine,
http_parser.rb and json, `jekyll build` wrote `/weft/build/out`, the deployment said "the router, serving the files in
`out`", and the router answered "Hello from Jekyll on Weft" and "Built by Jekyll 4.4.1". A third deploy installed no gem
("Bundle complete! ... 36 gems now installed" in 2 s). vmiddle installed 52 gems, compiling sassc (55 s), ran
`bundle exec middleman build`, which wrote `build/index.html`, and the router answered "Hello from Middleman on Weft",
"Middleman 4.6.3". The probe branch's build ran as `uid=65534(nobody)` on "ruby 3.3.14", read `SSL_CERT_FILE` at
`/weft/certificates/0.pem`, found no `/etc/weft` and no `/home/user`, got "Read-only file system" for `/usr/bin`, and of
`/tmp/weft-e2e` found only the folders leading to its own home in the project's cache, not the agent's token. Its `PATH`
was `/weft/build/node_modules/.bin:/weft/build/vendor/bin:/weft/build/vendor/bundle/ruby/3.3.0/bin` then the standard one.

## Last run

- Date: 2026-12-09
- Flow: Jekyll and Middleman (decision 0158): acme/vjekyll, a Jekyll 4 site with a Gemfile and no `package.json`, builds on Ruby's official image pulled once with buildah by its digest (`bundle install` compiling eventmachine and the rest, `jekyll build`) and serves the `out` its config names; a second deploy keeps the image and installs no gem; acme/vmiddle, a Middleman 4 site, builds into `build` and serves it; a probe branch's build runs as nobody on Ruby 3.3.14, reads the server's certificates at `/weft/certificates`, sees no `/etc/weft`, none of the server's home and of the agent's data only the folders to its own home, and cannot write the system
- Result: Pass (fixed: certificates under a folder the image keeps to root)
