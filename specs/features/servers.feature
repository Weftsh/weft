Feature: Servers
  A server's agent calls the control plane every few seconds; that is how Weft knows the server is there.
  A server that stops calling shows as offline, and its apps keep serving. Its team is told once, in the
  activity log, when it goes offline, and once more when it is back.

  Background:
    Given the control plane is running
    And a server is connected
    And the server takes its next job

  Scenario: A connected server shows up as online with its agent's version
    When I run `weft servers list`
    Then the command succeeds
    And it prints "srv_1"
    And it prints "online"

  Scenario: A server shows Server Hygiene & Patch Status when its agent reports posture
    Given the server reports 2 pending security updates and reboot required
    When I run `weft servers list`
    Then it prints Server Hygiene & Patch Status needing attention

  Scenario: A connected server shows where it is reached, which is where its apps' names will point
    When I run `weft servers list`
    Then it prints "ADDRESS"
    And it prints "127.0.0.1"

  Scenario: A server whose agent stops calling shows as offline
    When two minutes pass
    And I run `weft servers list`
    Then it prints "offline"

  Scenario: A server that goes offline is told once in the activity log, and once more when it is back
    When two minutes pass
    And Weft looks at its servers
    And Weft looks at its servers
    Then `weft activity` says once "srv_1 went offline: its apps keep serving as they were, and deploys to it wait until it is back"
    When the server takes its next job
    And Weft looks at its servers
    And Weft looks at its servers
    Then `weft activity` says once "srv_1 is back online after 2 minutes"
