Feature: An app gets more replicas when its traffic grows
  The router sends each request to the replica with the fewest in flight. When an app has more requests in
  flight than its replicas take, the agent adds replicas on the same server at once, before any server is
  added, and removes them one at a time once traffic stays low. A deploy starts as many replicas as production
  runs, and a replica leaves only once the router has let go of it, so no request is dropped (decision 0035).
  A replica takes eight requests at once until its answers say otherwise: one whose answers take twice as long
  as when it had one at a time takes fewer than it had then (decision 0170).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "v1"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: A spike in traffic adds replicas on the same server
    When 20 slow requests to shop.weft.test are in flight
    And the server takes its next turn
    Then the server runs three processes for shop
    And every request was answered

  Scenario: A rolling deploy across replicas drops no request
    Given 20 slow requests to shop.weft.test were in flight and the server took its next turn
    And requests to shop.weft.test keep arriving
    When the repository acme/shop changes to answer "v2"
    And I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "v2 at /"
    And the server runs three processes for shop
    And every request was answered

  Scenario: An app that answers slower as requests wait gets another replica before eight are in flight
    When the repository acme/shop changes to an app that answers one request at a time
    And I run `weft deploy shop`
    And the server takes its next job
    Then the server runs one process for shop
    When 10 requests to shop.weft.test are answered one after another
    And the server takes its next turn
    And 40 requests to shop.weft.test arrive 7 at a time
    And the server takes its next turn
    Then the server runs two processes for shop
    And every request was answered
