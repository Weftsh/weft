Feature: A project's whole log, read from its own servers
  The control plane keeps the newest lines of a project's logs. All of them stay on the servers that printed them, and
  `weft logs --whole` reads them from each server's router through a link the control plane signs, good for five
  minutes, so the whole log never passes through the control plane (decision 0085).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: The whole log reaches back past what the control plane keeps
    Given the repository acme/shop builds with "echo first-line; for n in $(seq 1 6000); do echo filler $n; done; echo last-line"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft logs shop --whole`
    Then it prints "build first-line"
    And it prints "build filler 3000"
    And it prints "build last-line"
    And the latest deployment's build log does not show "first-line"

  Scenario: A secret an app prints is redacted in the whole log too
    Given the repository acme/shop is an app that prints its DATABASE_URL variable
    And a server is connected
    And I ran `weft env set shop DATABASE_URL postgres://admin:hunter2@db/shop`
    And I ran `weft deploy shop`
    And the server took its next job
    And the server took its next job
    When I run `weft logs shop --whole`
    Then it prints "web connecting to [redacted]"
    And it does not print "hunter2"

  Scenario: Each server's link is on a host it routes, and lasts five minutes
    Given the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft --json logs shop --whole`
    Then it prints "https://shop.weft.test/.weft/logs?grant="
    And it prints "srv_1"

  Scenario: A link opens nothing once it has run out, on another host, or changed
    Given the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And I ran `weft access allow shop share-links`
    And I have the link to shop's whole log
    Then the link gets status 200
    And the link asked on "feature-login--shop.preview.test" gets status 404
    And the link with its grant changed gets status 404
    And a link with a share link for its grant gets status 404
    When 6 minutes pass
    Then the link gets status 404
