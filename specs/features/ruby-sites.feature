Feature: Jekyll and Middleman sites build on Ruby's system, as on Vercel
  A Jekyll or Middleman site deploys as it does on Vercel, with or without a package.json (decision 0158). Its build
  runs on Ruby's official image, pinned by its digest, which the server pulls once and keeps; Bundler's settings are
  Vercel's, so what `bundle install` puts in vendor/bin is found by the build command. A server that cannot build on
  that image says so, and builds nothing.

  Background:
    Given the control plane is running

  Scenario: A Jekyll site builds on Ruby's system, which the server pulls once and keeps
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Jekyll site whose index says "Hello from Jekyll"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    Then the latest deployment's build log shows "Ruby's system, docker.io/library/ruby:3.3.14-bookworm, pulled"
    And the router on that server answers "shop.weft.test" with "Hello from Jekyll"
    When I run `weft deploy shop`
    And the server takes its next job
    Then the latest deployment's build log shows "Ruby's system, docker.io/library/ruby:3.3.14-bookworm, kept on this server"

  Scenario: A server that cannot build images builds no Jekyll site, and says why
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Jekyll site whose index says "Hello"
    And a server that cannot build images is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "this site builds on Ruby's system, which this server cannot provide"
