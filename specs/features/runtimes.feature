Feature: Runtimes come from Weft
  A server needs no Node of its own (decision 0090). The agent fetches the Node a repository asks for (engines.node,
  else .nvmrc, else .node-version; the newest LTS release when it asks for none) and its package manager, checks each
  against what nodejs.org and the npm registry publish, keeps it on the server, and builds and runs the app on it. The
  deployment says which versions it runs on.

  Background:
    Given the control plane is running
    And Node 20.18.1, 22.11.0 (LTS) and 23.3.0 are published
    And pnpm 9.15.0 is published, and is pnpm's latest

  @pending
  Scenario: A repository that asks for no version builds on the newest LTS Node
    Given I ran `weft projects create site --repo acme/site`
    And the repository acme/site has a package.json that builds with "node --version > out.txt && mkdir -p out && mv out.txt out/index.html" into "out"
    And a server with no Node of its own is connected
    And I ran `weft deploy site`
    And the server took its next job
    When I run `weft deployments list site`
    Then it prints "runs on Node 22.11.0 with npm"
    And the build's log says "Node 22.11.0, fetched from"
    And "site.weft.test" answers "v22.11.0"

  @pending
  Scenario: engines.node picks the newest release in its range
    Given I ran `weft projects create site --repo acme/site`
    And the repository acme/site has a package.json asking for Node "20.x" that builds with "node --version > out.txt && mkdir -p out && mv out.txt out/index.html" into "out"
    And a server with no Node of its own is connected
    And I ran `weft deploy site`
    And the server took its next job
    Then "site.weft.test" answers "v20.18.1"

  @pending
  Scenario: The package manager packageManager names is fetched too, at its version
    Given I ran `weft projects create site --repo acme/site`
    And the repository acme/site has a package.json with packageManager "pnpm@9.15.0" that builds with "pnpm --version > out.txt && mkdir -p out && mv out.txt out/index.html" into "out"
    And a server with no Node of its own is connected
    And I ran `weft deploy site`
    And the server took its next job
    When I run `weft deployments list site`
    Then it prints "runs on Node 22.11.0 with pnpm 9.15.0"
    And "site.weft.test" answers "9.15.0"

  @pending
  Scenario: The app runs on the Node its build ran on
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json asking for Node "20" whose web process answers with its Node version
    And a server with no Node of its own is connected
    And I ran `weft deploy shop`
    And the server took its next job
    Then "shop.weft.test" answers "v20.18.1"

  @pending
  Scenario: A later build uses the Node the server keeps
    Given I ran `weft projects create site --repo acme/site`
    And the repository acme/site has a package.json that builds with "mkdir -p out && echo hello > out/index.html" into "out"
    And a server with no Node of its own is connected
    And I ran `weft deploy site`
    And the server took its next job
    When I run `weft deploy site`
    And the server takes its next job
    Then the build's log says "Node 22.11.0, kept on this server"

  @pending
  Scenario: A range no release satisfies fails the build, saying so
    Given I ran `weft projects create site --repo acme/site`
    And the repository acme/site has a package.json asking for Node "15.99" that builds with "true" into "."
    And a server with no Node of its own is connected
    And I ran `weft deploy site`
    And the server took its next job
    When I run `weft deployments list site`
    Then it prints "No Node release matches 15.99 (engines.node)"

  @pending
  Scenario: A download that does not match its published sum is refused, and nothing is kept
    Given Node 22.11.0's archive was changed after its sums were published
    And I ran `weft projects create site --repo acme/site`
    And the repository acme/site has a package.json that builds with "true" into "."
    And a server with no Node of its own is connected
    And I ran `weft deploy site`
    And the server took its next job
    When I run `weft deployments list site`
    Then it prints "node-v22.11.0-linux-"
    And it prints "does not match SHASUMS256.txt"
    And the server keeps no Node 22.11.0

  @pending
  Scenario: A repository with no package.json gets no runtime
    Given I ran `weft projects create site --repo acme/site`
    And the repository acme/site builds with "mkdir -p out && echo hello > out/index.html" into "out"
    And a server with no Node of its own is connected
    And I ran `weft deploy site`
    And the server took its next job
    When I run `weft deployments list site`
    Then it does not print "runs on Node"
