Feature: Builds on your servers
  A connected server's agent claims each deploy's build, runs the commands the repository asks for, and
  reports back. A ready build of main goes live; a failed one says why and leaves production alone.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A deploy is built on a connected server and goes live
    Given the repository acme/shop builds with "mkdir -p dist && echo hello > dist/index.html"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the build on the server has "dist/index.html"
    And production serves the latest deployment

  Scenario: A failing build says why and production stays as it was
    Given the repository acme/shop builds with "echo 'Error: DATABASE_URL is not set' >&2; exit 1"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server reported "Error: DATABASE_URL is not set"
    And `weft deployments list shop` shows the latest deployment as "failed"
    And nothing is in production

  Scenario: With nothing to build, a server waits
    Given a server is connected
    When the server takes its next job
    Then it had nothing to do
