Feature: A smoke test and a screenshot of each preview
  The server that builds a branch's preview requests its front page through its router once the preview is routed,
  and takes a picture of it in headless Chrome. The deployment keeps how it answered; the pull request's comment shows
  that and the picture, which the preview's own server serves to anyone with its address (decision 0084).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"

  Scenario: A preview's pull request shows its smoke test and its screenshot
    Given a server is connected
    And pull request #7 from "feature/login" is open on acme/shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    And the server smoke-tests its new previews
    Then pull request #7 has one comment from Weft saying "Smoke test: `GET /` answered 200 in"
    And pull request #7 has one comment from Weft showing the preview's screenshot
    And the router on that server serves the screenshot as a PNG to someone who has not signed in

  Scenario: What a preview answered is told before its picture is taken
    Given a server is connected
    And pull request #7 from "feature/login" is open on acme/shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    And the server has requested its new previews' front pages, and Chrome has drawn none of them yet
    Then pull request #7 has one comment from Weft saying "Smoke test: `GET /` answered 200 in"
    When Chrome has drawn them
    Then pull request #7 has one comment from Weft showing the preview's screenshot

  Scenario: The deployment keeps how its smoke test went
    Given a server is connected
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When the server smoke-tests its new previews
    And I run `weft deployments list shop`
    Then it prints "smoke test: GET / answered 200 in"

  Scenario: A preview that fails says so
    Given the repository acme/shop is an app that answers every request with status 500
    And a server is connected
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When the server smoke-tests its new previews
    And I run `weft deployments list shop`
    Then it prints "smoke test: GET / answered 500 in"

  Scenario: Why there is no screenshot is told without what let Chrome in
    Given the repository acme/shop is an app that answers "nothing Chrome can draw"
    And a server is connected
    And pull request #7 from "feature/login" is open on acme/shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    And the server smoke-tests its new previews
    Then pull request #7 has one comment from Weft saying "no screenshot: "
    And pull request #7 has one comment from Weft saying "/?weft-smoke=[redacted]"
    When I run `weft deployments list shop`
    Then it prints "/?weft-smoke=[redacted]"

  Scenario: Production is not smoke-tested
    Given a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the server smoke-tests its new previews
    And I run `weft deployments list shop`
    Then it does not print "smoke test:"

  Scenario: A screenshot's address opens nothing else
    Given a server is connected
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When the server smoke-tests its new previews
    Then the router on that server answers 404 for a screenshot address it never made
    And a program asking for "feature-login--shop.preview.test/" with a grant the server did not make gets status 401
