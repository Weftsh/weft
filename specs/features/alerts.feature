Feature: Alerts by email
  What the team is told in its activity log of its servers, its limit, its production and a takedown is mailed to
  the addresses it names, each once it has confirmed it wants them: a server gone offline and back, the servers limit
  near, production down and back up. Never twice, never to an address that did not confirm, and at most 30 an hour
  (decision 0100). Offline mails wait for sustained quiet and skip blips inside the debounce; first-deploy TLS
  failures wait for ACME (decision 0196). Production-down mail waits a configurable downtime delay and can pause
  during deploys (decision 0197).

  Background:
    Given the control plane is running and sends mail
    And a server is connected
    And the server takes its next job

  Scenario: An address gets nothing until it confirms
    When I run `weft alerts add ops@example.com`
    Then it prints "ops@example.com will get alerts once it confirms: a link is on its way"
    And ops@example.com was mailed "Confirm Weft alerts" with a link
    And `weft alerts` shows "ops@example.com" waiting for confirmation
    When two minutes pass
    And Weft looks at its servers
    And Weft sends its alerts
    Then ops@example.com was mailed nothing more

  Scenario: An address that has not confirmed is mailed another link only every ten minutes
    Given I ran `weft alerts add ops@example.com`
    When I run `weft alerts add ops@example.com`
    Then the command fails with exit code 9 saying "ops@example.com was mailed lately: name it again in 10 minutes"
    When I run `weft alerts remove ops@example.com`
    And I run `weft alerts add ops@example.com`
    Then the command fails with exit code 9 saying "name it again in 10 minutes"
    When 10 minutes pass
    And I run `weft alerts add ops@example.com`
    Then it prints "ops@example.com will get alerts once it confirms: a link is on its way"

  Scenario: A confirmed address is mailed once when a server goes offline, and once when it is back
    Given ops@example.com confirmed Weft's alerts
    When two minutes pass
    And Weft looks at its servers
    And Weft looks at its servers
    And Weft sends its alerts
    Then ops@example.com was mailed nothing more
    When two minutes pass
    And Weft sends its alerts
    And Weft sends its alerts
    Then ops@example.com was mailed once "Weft: srv_1 went offline"
    When the server takes its next job
    And Weft looks at its servers
    And Weft sends its alerts
    Then ops@example.com was mailed once "Weft: srv_1 is back online after 4 minutes"

  Scenario: A server that recovers inside the offline mail debounce is not mailed
    Given ops@example.com confirmed Weft's alerts
    When two minutes pass
    And Weft looks at its servers
    And Weft sends its alerts
    Then ops@example.com was mailed nothing more
    When the server takes its next job
    And Weft looks at its servers
    And Weft sends its alerts
    Then ops@example.com was mailed nothing more

  Scenario: The page a confirmation link opens confirms on a press, not on being opened
    Given I ran `weft alerts add ops@example.com`
    When the link mailed to ops@example.com is opened
    Then the page asks to confirm alerts for ops@example.com
    And `weft alerts` shows "ops@example.com" waiting for confirmation
    When Confirm is pressed on it
    Then `weft alerts` shows "ops@example.com" confirmed

  Scenario: Production going down is mailed
    Given ops@example.com confirmed Weft's alerts
    And I ran `weft alerts settings set --downtime-alert-delay 60 --pause-alerts-during-deploy off`
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop changes to answer "hello"
    And I ran `weft deploy shop`
    And the server took its next job
    And Weft checked production
    When the app's process on that server dies
    And a minute later Weft checks production
    And a minute later Weft checks production
    And a minute later Weft checks production
    And Weft sends its alerts
    Then ops@example.com was mailed once "Weft: shop's production is down [prj_1]"

  Scenario: A send that fails is tried again
    Given ops@example.com confirmed Weft's alerts
    And the mail server refuses the next mail
    When two minutes pass
    And Weft looks at its servers
    When two minutes pass
    And Weft sends its alerts
    Then ops@example.com was mailed nothing more
    When two minutes pass
    And Weft sends its alerts
    Then ops@example.com was mailed once "Weft: srv_1 went offline"

  Scenario: A removed address is mailed nothing more
    Given ops@example.com confirmed Weft's alerts
    When I run `weft alerts remove ops@example.com`
    And two minutes pass
    And Weft looks at its servers
    And Weft sends its alerts
    Then ops@example.com was mailed nothing more

  Scenario: An address that could split a mail's header is refused
    When I run `weft alerts add "ops@example.com\r\nBcc: everyone@example.com"`
    Then it fails with "not an email address"

  Scenario: A control plane that sends no mail says so
    Given the control plane is running without mail
    When I run `weft alerts add ops@example.com`
    Then it fails with "this control plane sends no mail: alerts are in the activity log (`weft activity`)"
