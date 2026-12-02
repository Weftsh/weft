Feature: Logs
  What every process of a project prints is in one stream, `weft logs`, for people and for coding agents
  (the MCP tool reads the same). The values of the project's variables never reach it: a line that prints
  one shows `[redacted]` instead.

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
