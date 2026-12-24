Feature: Metrics
  What each app did, minute by minute: the requests it answered, by how they were answered, how long their
  answers took, the bytes it sent, and the CPU and memory it used, for people (`weft metrics`) and for coding
  agents (the MCP tool reads the same). The router on its server counts every request; the agent beside it adds
  what the app used and sends each minute as it goes, so a deploy's effect shows within seconds. A day of
  minutes is kept (decision 0054).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: An app's requests are counted by how they were answered
    When the router on that server is asked for "shop.weft.test/" 3 times
    And the router on that server is asked for "shop.weft.test/status/404", which the app answers 404
    And the router on that server is asked for "shop.weft.test/status/503", which the app answers 503
    And the server takes its next turn
    Then `weft metrics shop` shows "5 requests (3 2xx, 0 3xx, 1 4xx, 1 5xx)"
    And `weft metrics shop --json` says how long the answers took and how much memory the app held

  Scenario: Each deployment's minutes are read apart
    Given the router on that server was asked for "shop.weft.test/" 2 times and the server took its next turn
    When the repository acme/shop changes to answer "goodbye"
    And I run `weft deploy shop`
    And the server takes its next job
    And the router on that server is asked for "shop.weft.test/" 3 times
    And the server takes its next turn
    Then `weft metrics shop` shows "5 requests (5 2xx, 0 3xx, 0 4xx, 0 5xx)"
    And the newest deployment's metrics show "3 requests (3 2xx, 0 3xx, 0 4xx, 0 5xx)"

  Scenario: The fullest instance shows how near its memory limit an app comes
    Given the newest deployment's app uses 84 MB of memory
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And the newest deployment's app uses 61 MB of memory
    When the server takes its next turn
    Then `weft metrics shop` shows "Fullest instance: production 84 of 512 MB, previews 61 of 256 MB"
    And the newest deployment's metrics show "Fullest instance: previews 61 of 256 MB"

  Scenario: A deployment production leaves in a rollback keeps production's memory, also once it is started again
    Given the repository acme/shop changes to answer "goodbye"
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft rollback shop`
    And the server takes its next turn
    And the app's process on that server dies
    And the server takes its next turn
    And the newest deployment's app uses 240 MB of memory
    And the server takes its next turn
    Then the newest deployment's metrics show "previews 240 of 512 MB"

  Scenario: A preview that production served itself gets a preview's memory again once it uses little enough
    Given the repository acme/shop changes to answer "goodbye"
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And the newest deployment's app uses 240 MB of memory
    And production is pointed at deployment 2 itself, as before decision 0248
    When the server takes its next turn
    And I run `weft rollback shop`
    And the server takes its next turn
    Then the newest deployment's metrics show "previews 240 of 512 MB"
    When the newest deployment's app uses 200 MB of memory
    And the server takes its next turn
    Then the newest deployment's metrics show "previews 200 of 256 MB"

  Scenario: A project nothing has asked for yet says so
    When I run `weft projects create blog --repo acme/blog`
    Then `weft metrics blog` shows "Nothing counted for blog in the last 60 minutes"
