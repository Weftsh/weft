Feature: Logs
  What every process of a project prints is in one stream, `weft logs`, for people and for coding agents
  (the MCP tool reads the same), its builds' output included, as they run. Each build's output is also kept
  with its deployment, `weft deployments logs`, after the stream has moved on. The values of the project's
  variables never reach either: a line that prints one shows `[redacted]` instead.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: An app's output is in its project's logs
    Given the repository acme/shop is an app that logs each request
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    And the router on that server is asked for "shop.weft.test/checkout"
    And the server takes its next job
    Then `weft logs shop` shows "listening" from "web"
    And `weft logs shop` shows "GET /checkout" from "web"

  Scenario: Variables' values are redacted from logs
    Given the repository acme/shop is an app that prints its DATABASE_URL variable
    And a server is connected
    And I ran `weft env set shop DATABASE_URL postgres://admin:hunter2@db/shop`
    When I run `weft deploy shop`
    And the server takes its next job
    And the server takes its next job
    Then `weft logs shop` shows "connecting to [redacted]" from "web"
    And `weft logs shop` does not show "hunter2"

  Scenario: A build's output is in the logs as it runs, and kept with its deployment
    Given the repository acme/shop builds with "for n in 1 2 3; do echo step $n; done; echo 'compiled 3 pages'"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then `weft logs shop` shows "compiled 3 pages" from "build"
    And the latest deployment's build log shows "$ for n in 1 2 3"
    And the latest deployment's build log shows "step 1"
    And the latest deployment's build log shows "compiled 3 pages"

  Scenario: A failed build's whole output is kept, its start too
    Given the repository acme/shop builds with "echo 'npm warn deprecated left-pad'; for n in $(seq 1 30); do echo line $n; done; echo 'Error: DATABASE_URL is not set' >&2; exit 1"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then `weft deployments list shop` shows the latest deployment as "failed"
    And `weft deployments list shop` does not say "npm warn deprecated left-pad"
    And the latest deployment's build log shows "npm warn deprecated left-pad"
    And the latest deployment's build log shows "Error: DATABASE_URL is not set"

  Scenario: The build log of a push that was skipped says that nothing was built, and why
    Given the repository acme/shop has this vercel.json:
      """
      { "git": { "deploymentEnabled": { "docs/*": false } } }
      """
    And a server is connected
    When GitHub delivers a push of "docs/intro" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    And shop's 50 newest build logs are of other builds
    Then the latest deployment's build log shows "Nothing was built: vercel.json's git.deploymentEnabled turns off deploys of `docs/intro`"

  Scenario: Variables' values are redacted from build logs
    Given the repository acme/shop builds with "echo connecting to $DATABASE_URL"
    And a server is connected
    And I ran `weft env set shop DATABASE_URL postgres://admin:hunter2@db/shop`
    When I run `weft deploy shop`
    And the server takes its next job
    Then the latest deployment's build log shows "connecting to [redacted]"
    And the latest deployment's build log does not show "hunter2"
    And `weft logs shop` does not show "hunter2"

  Scenario: A failed build's error does not show variables' values
    Given the repository acme/shop builds with "echo connecting to $DATABASE_URL; exit 1"
    And a server is connected
    And I ran `weft env set shop DATABASE_URL postgres://admin:hunter2@db/shop`
    When I run `weft deploy shop`
    And the server takes its next job
    Then `weft deployments list shop` says "connecting to [redacted]"
    And `weft deployments list shop` does not say "hunter2"

  Scenario: An app that stops before it listens does not show variables' values in its error
    Given the repository acme/shop is an app that prints its DATABASE_URL variable and stops
    And a server is connected
    And I ran `weft env set shop DATABASE_URL postgres://admin:hunter2@db/shop`
    When I run `weft deploy shop`
    And the server takes its next job
    Then `weft deployments list shop` says "connecting to [redacted]"
    And `weft deployments list shop` does not say "hunter2"
