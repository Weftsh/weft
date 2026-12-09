Feature: Hugo and Zola sites build on the program Vercel would use
  A Hugo or Zola site deploys as it does on Vercel, with no package.json (decision 0157). The server fetches the
  program from its GitHub releases, at the version HUGO_VERSION or ZOLA_VERSION names, else Vercel's default (Hugo
  0.58.2, Zola 0.13.0), checks it before keeping it (Hugo against its published sums, Zola against a sum Weft pins or
  GitHub's digest), and builds the site with it. The deployment says which release it ran.

  Background:
    Given the control plane is running
    And Node 20.18.1, 22.11.0 (LTS) and 23.3.0 are published

  Scenario: A Zola site builds on Vercel's default Zola, fetched and checked by the server
    Given Zola 0.13.0 is published on GitHub, with a sum Weft pins
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Zola site whose index says "Hello from Zola"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "runs on Node 22.11.0 with npm and Zola 0.13.0"
    And the latest deployment's build log shows "Zola 0.13.0, fetched from"
    And the router on that server answers "shop.weft.test" with "Hello from Zola"

  Scenario: HUGO_VERSION names the Hugo a site builds on
    Given Hugo 0.139.0 is published on GitHub, with its sums
    And I ran `weft projects create docs --repo acme/docs`
    And the repository acme/docs is a Hugo site whose index says "Hello from Hugo"
    And I ran `weft env set docs HUGO_VERSION 0.139.0`
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy docs`
    And the server took its next job
    When I run `weft deployments list docs`
    Then it prints "runs on Node 22.11.0 with npm and Hugo 0.139.0"
    And the router on that server answers "docs.weft.test" with "Hello from Hugo"

  Scenario: A release GitHub keeps a digest of is checked by it
    Given Zola 0.21.0 is published on GitHub, with GitHub's digest
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Zola site whose index says "Hello from Zola 0.21"
    And I ran `weft env set shop ZOLA_VERSION 0.21.0`
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    Then the router on that server answers "shop.weft.test" with "Hello from Zola 0.21"

  Scenario: A release nothing can check is refused, and nothing of it is kept
    Given Zola 0.15.0 is published on GitHub, with no digest and no sum Weft pins
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Zola site whose index says "Hello"
    And I ran `weft env set shop ZOLA_VERSION 0.15.0`
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "Zola 0.15.0 cannot be checked"
    And it prints "Weft pins no sum of it"
    And the server keeps no Zola 0.15.0

  Scenario: A version variable that names no version fails the build, saying so
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is a Zola site whose index says "Hello"
    And I ran `weft env set shop ZOLA_VERSION latest`
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "ZOLA_VERSION is `latest`, which is not a version"
