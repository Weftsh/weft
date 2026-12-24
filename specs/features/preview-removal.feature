Feature: A removed preview stays away until its branch is deployed again
  A preview that was removed is stopped on its server, and nothing brings it back but a deploy of its branch: a push, of
  the commit it was built from too, or a deploy someone asks for (decision 0258). Then it is there in full, at the address
  it had. What waited to be built for it is not built, and nobody is told that a deploy failed.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    And I ran `weft bypass create shop`

  Scenario: A push of the commit it was built from brings it back at the same address
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    When the preview of feature/login is removed
    And the server refreshes its routes
    Then the server runs no process for shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then shop has 2 deployments
    When the server takes its next job
    And an agent opens "feature-login--shop.preview.test/hello" with the bypass token
    Then it gets "Hello from the app at /hello"

  Scenario: A changed variable does not bring it back
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When the preview of feature/login is removed
    And I run `weft env set shop GREETING hello`
    Then shop has 1 deployment
    And it does not print "feature/login"

  Scenario: A build that waits as its preview is removed is not built
    Given I ran `weft deploy shop --branch feature/login`
    When the preview of feature/login is removed
    And the server takes its next job
    Then the server had nothing to do
    And `weft deployments list shop` shows the latest deployment as "skipped"
    And `weft deployments list shop` says "its preview was removed before it was built"

  Scenario: A preview removed while it is built is stopped once its build has ended
    Given shop's build goes on until its preview is removed
    And I ran `weft deploy shop --branch feature/login`
    When the preview of feature/login is removed while the server builds it
    And the server refreshes its routes
    Then the server runs no process for shop
    And `weft deployments list shop` shows the latest deployment as "ready"
