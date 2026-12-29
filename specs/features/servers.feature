Feature: Servers
  A server's agent calls the control plane every few seconds; that is how Weft knows the server is there.
  A server that stops calling shows as offline, and its apps keep serving. Its team is told once, in the
  activity log, when it goes offline, and once more when it is back.
  Why a deploy or a freeze went wrong is often only in the lines of Weft's own agent and router on that server. Its team
  can have them sent to whoever runs the control plane, and stop it again; until somebody does, none are (decision 0939).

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

  Scenario: A server says how full its disk is, and needs attention before Weft has to act on it
    Given the server reports a disk 43% full, and every other check well
    When I run `weft servers diagnose srv_1`
    Then it prints "Its disk is 43% full."
    And it prints "Server Hygiene & Patch Status is ok"
    Given the server reports a disk 84% full, and every other check well
    When I run `weft servers list`
    Then it prints "hygiene attention: 0 security updates, disk 84% full"
    When I run `weft servers diagnose srv_1`
    Then it prints "Its disk is 84% full."

  Scenario: A server says whether Weft blocks SSH guessing on it, and how many addresses when it last reported
    Given the server reports SSH guessing blocked for 3 addresses, and SSH passwords on
    When I run `weft servers diagnose srv_1`
    Then it prints "SSH guessing is blocked: 3 addresses when it last reported."
    And it prints "Server Hygiene & Patch Status is attention: 0 security updates, SSH passwords on."
    Given the server reports SSH guessing not blocked, and SSH passwords on
    When I run `weft servers diagnose srv_1`
    Then it prints "Weft is not blocking SSH guessing."
    And it prints "0 security updates, SSH passwords on, guessing not blocked by Weft."

  Scenario: A connected server shows where it is reached, which is where its apps' names will point
    When I run `weft servers list`
    Then it prints "ADDRESS"
    And it prints "127.0.0.1"

  Scenario: A server whose agent stops calling shows as offline
    When two minutes pass
    And I run `weft servers list`
    Then it prints "offline"

  Scenario: A server that reports on its apps shows as online while its next claim is late
    When the server reports its traffic for two minutes without asking for work
    And I run `weft servers list`
    Then it prints "online"

  Scenario: A server that goes offline is told once in the activity log, and once more when it is back
    When two minutes pass
    And Weft looks at its servers
    And Weft looks at its servers
    Then `weft activity` says once "srv_1 went offline: its apps keep serving as they were, and deploys to it wait until it is back"
    When the server takes its next job
    And Weft looks at its servers
    And Weft looks at its servers
    Then `weft activity` says once "srv_1 is back online after 2 minutes"

  Scenario: A team has a server send Weft's own log lines to whoever runs the control plane, and stops it
    Given the control plane sends its own log lines to PostHog
    When I run `weft servers weft-logs srv_1 on`
    Then the command succeeds
    And it prints "Weft's own agent and router on srv_1 send their log lines (warnings and errors) to this control plane"
    And it prints "to the PostHog project of whoever runs it"
    And it prints "Not sent: your apps' logs, build output, variables, request paths and visitors' addresses."
    And it prints "A server whose agent is older sends nothing until it has taken a newer release."
    When srv_1's agent sends the line "an app did not freeze" of its own
    And I run `weft servers list`
    Then it prints "switched on to send Weft's own log lines to whoever runs the control plane"
    When I run `weft servers weft-logs srv_1 off`
    Then the command succeeds
    And it prints "None of the log lines of Weft's own agent and router on srv_1 are passed on."
    When srv_1's agent sends the line "an app did not wake" of its own
    And I run `weft servers list`
    Then it does not print "switched on to send Weft's own log lines"
    When I run `weft servers weft-logs srv_1 on`
    And srv_1's agent sends the line "an app did not stop" of its own
    Then PostHog has the lines "an app did not freeze" and "an app did not stop" of srv_1, and no other
    And `weft activity` says once "switched off"

  Scenario: What cannot be switched on is refused, and says what to do
    When I run `weft servers weft-logs srv_1 on`
    Then the command fails with exit code 6
    And it fails with "whoever runs it turns that on with WEFT_POSTHOG_LOGS=1"
    When I run `weft servers weft-logs srv_1 off`
    Then the command succeeds
    Given the control plane sends its own log lines to PostHog
    When I run `weft servers weft-logs srv_1 maybe`
    Then the command fails with exit code 3
    And it fails with "`maybe` is not on or off"
    When I run `weft servers weft-logs srv_9 on`
    Then the command fails with exit code 5
    And it fails with "no server srv_9 of this team has called in"
    Given I ran `weft servers remove srv_1`
    When I run `weft servers weft-logs srv_1 on`
    Then the command fails with exit code 6
    And it fails with "connect it again with `weft servers connect <host>` first"
