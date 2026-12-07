Feature: Full metrics, read from a project's own servers
  The control plane keeps a day of each app's minutes. Each server's router keeps two weeks of them, with the busiest
  routes and the slowest requests, and `weft metrics --full` reads them from each server's router through a link the
  control plane signs, good for five minutes, so they never pass through the control plane (decision 0099).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: The busiest routes, with ids made one, and the slowest requests
    # Five requests in all, since a minute keeps its five slowest, whichever they are.
    When the router on that server is asked for "shop.weft.test/orders/1234" 2 times
    And the router on that server is asked for "shop.weft.test/orders/98?token=hunter2" 2 times
    And the router on that server is asked for "shop.weft.test/status/503", which the app answers 503
    And I run `weft metrics shop --full`
    Then it prints "5 requests (4 2xx, 0 3xx, 0 4xx, 1 5xx)"
    And it prints "/orders/:id"
    And it prints "GET /orders/1234"
    And it prints "GET /orders/98"
    And it prints "GET /status/503"
    And it does not print "hunter2"

  Scenario: A server keeps two weeks of minutes, where the control plane keeps a day
    Given the router on that server was asked for "shop.weft.test/" 4 times and the server took its next turn
    When 3 days pass
    And the router on that server writes what it counted
    Then `weft metrics shop --minutes 1440` shows "Nothing counted for shop in the last 1440 minutes"
    And `weft metrics shop --full --minutes 10080` shows "4 requests (4 2xx, 0 3xx, 0 4xx, 0 5xx)"

  Scenario: Each server's link is on a host it routes, and lasts five minutes
    When I run `weft --json metrics shop --full`
    Then it prints "https://shop.weft.test/.weft/metrics?grant="
    And it prints "srv_1"

  Scenario: A link opens the metrics with its own grant only, until it runs out
    Given I have the link to shop's full metrics
    Then the link gets status 200
    And the link with its grant changed gets status 404
    And the link with a whole log's grant for its grant gets status 404
    When 6 minutes pass
    Then the link gets status 404
