Feature: Runtimes come from Weft
  A server needs no Node of its own (decision 0090). The agent fetches the Node a repository asks for (a project's
  node_version override, else engines.node, else .nvmrc, else .node-version; Node 22 LTS when it asks for none) and
  its package manager, checks each against what nodejs.org and the npm registry publish, keeps it on the server, and
  builds and runs the app on it. The deployment says which versions it runs on.

  Background:
    Given the control plane is running
    And Node 20.18.1, 22.11.0 (LTS) and 23.3.0 are published
    And pnpm 9.15.0 is published, and is pnpm's latest

  Scenario: A repository that asks for no version builds on Node 22 LTS
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json that builds with "mkdir -p out && node --version > out/index.html" into "out"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "runs on Node 22.11.0 with npm"
    And the latest deployment's build log shows "Node 22.11.0, fetched from"
    And the router on that server answers "shop.weft.test" with "v22.11.0"

  Scenario: A project's node_version wins over engines.node
    Given I ran `weft projects create shop --repo acme/shop --node-version 22`
    And the repository acme/shop has a package.json asking for Node "20.x" that builds with "mkdir -p out && node --version > out/index.html" into "out"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    Then the router on that server answers "shop.weft.test" with "v22.11.0"

  Scenario: engines.node picks the newest release in its range
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json asking for Node "20.x" that builds with "mkdir -p out && node --version > out/index.html" into "out"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    Then the router on that server answers "shop.weft.test" with "v20.18.1"

  Scenario: The package manager packageManager names is fetched too, at its version
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json with packageManager "pnpm@9.15.0" that builds with "mkdir -p out && pnpm --version > out/index.html" into "out"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "runs on Node 22.11.0 with pnpm 9.15.0"
    And the router on that server answers "shop.weft.test" with "9.15.0"

  Scenario: A command that runs a package manager the repository names nowhere gets it, at its latest
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json that builds with "mkdir -p out && pnpm --version > out/index.html" into "out"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "runs on Node 22.11.0 with pnpm 9.15.0"
    And the router on that server answers "shop.weft.test" with "9.15.0"

  Scenario: A pnpm lockfile with no packageManager builds on the pnpm its lockfile's version asks for, as on Vercel
    Given pnpm 10.34.9 is published
    And pnpm 12.26.0 is published as a program for each kind of server, and is pnpm's latest
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json that builds with "mkdir -p out && pnpm --version > out/index.html" into "out"
    And its pnpm-lock.yaml says lockfileVersion '9.0'
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "runs on Node 22.11.0 with pnpm 10.34.9"
    And the router on that server answers "shop.weft.test" with "10.34.9"

  Scenario: pnpm from 12 builds with its own program for the server, which its install script would put in place
    Given pnpm 12.26.0 is published as a program for each kind of server, and is pnpm's latest
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json with packageManager "pnpm@12.26.0" that builds with "mkdir -p out && pnpm --version > out/index.html" into "out"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "runs on Node 22.11.0 with pnpm 12.26.0"
    And the router on that server answers "shop.weft.test" with "12.26.0"

  Scenario: The app runs on the Node its build ran on
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json asking for Node "20" and a Procfile whose web process answers with its Node version
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    Then the router on that server answers "shop.weft.test" with "v20.18.1"

  Scenario: A rebuild runs on the Node its first build ran on, though a newer LTS release came out since
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json that builds with "mkdir -p out && node --version > out/index.html" into "out"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And Node 24.11.1, a newer LTS release, is published since
    When the server starts again with a new data folder
    And the server takes its next job
    Then the router on that server answers "shop.weft.test" with "v22.11.0"
    And shop still has one deployment, and production serves it

  Scenario: A later build uses the Node the server keeps
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json that builds with "mkdir -p out && echo hello > out/index.html" into "out"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deploy shop`
    And the server takes its next job
    Then the latest deployment's build log shows "Node 22.11.0, kept on this server"

  Scenario: A range no release satisfies fails the build, saying so
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json asking for Node "15.99" that builds with "true" into "."
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "No Node release matches 15.99 (engines.node)"

  Scenario: A download that does not match its published sum is refused, and nothing is kept
    Given Node 22.11.0's archive was changed after its sums were published
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a package.json that builds with "true" into "."
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it prints "node-v22.11.0-linux-"
    And it prints "does not match SHASUMS256.txt"
    And the server keeps no Node 22.11.0

  Scenario: A repository with no package.json gets no runtime
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo hello > out/index.html" into "out"
    And a server that fetches each repository's runtime is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deployments list shop`
    Then it does not print "runs on Node"
