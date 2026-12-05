Feature: Apps run on your servers
  A repository with a web process (a Procfile's `web:` line) runs as an app on the server that built it:
  Weft starts it with a PORT, sends it its URL's traffic once it listens, WebSockets included, never serves
  its source as files, and stops the revisions nothing routes to any more.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A web process gets its URL's traffic once it listens
    Given the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/anything" with "Hello from the app at /anything"
    And the router on that server answers "shop.weft.test/server.py" with "Hello from the app at /server.py"

  Scenario: An app keeps serving while its server is offline
    Given the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    And two minutes pass
    And Weft looks at its servers
    Then `weft activity` says once "srv_1 went offline: its apps keep serving as they were, and deploys to it wait until it is back"
    And the router on that server answers "shop.weft.test/anything" with "Hello from the app at /anything"

  Scenario: An app whose platform.json names its web process runs the same way
    Given the repository acme/shop is an app whose platform.json answers "Hello from platform.json"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/anything" with "Hello from platform.json at /anything"

  Scenario: A WebSocket reaches the app and stays open both ways
    Given the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then a WebSocket to "shop.weft.test/live" through the router on that server carries "ping" both ways

  Scenario: An app that never listens fails its deploy and says why
    Given the repository acme/shop is an app whose web process says "Error: DATABASE_URL is not set" and exits
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server reported "Error: DATABASE_URL is not set"
    And nothing is in production

  Scenario: A new production deploy replaces the old process
    Given the repository acme/shop is an app that answers "v1"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the repository acme/shop changes to answer "v2"
    And I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "v2 at /"
    And the server runs one process for shop

  Scenario: A release command runs before the deploy takes traffic, and its failure stops the deploy
    Given the repository acme/shop is an app whose release command says "Error: migration 0042 failed" and exits
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server reported "Error: migration 0042 failed"
    And nothing is in production
