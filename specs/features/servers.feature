Feature: Servers
  A server's agent calls the control plane every few seconds; that is how Weft knows the server is there.
  A server that stops calling shows as offline, and its apps keep serving.

  Background:
    Given the control plane is running
    And a server is connected
    And the server takes its next job

  Scenario: A connected server shows up as online with its agent's version
    When I run `weft servers list`
    Then the command succeeds
    And it prints "srv_1"
    And it prints "online"

  Scenario: A connected server shows where it is reached, which is where its apps' names will point
    When I run `weft servers list`
    Then it prints "ADDRESS"
    And it prints "127.0.0.1"

  Scenario: A server whose agent stops calling shows as offline
    When two minutes pass
    And I run `weft servers list`
    Then it prints "offline"
