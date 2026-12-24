@browser
Feature: The dashboard: brief GET retries and buffered client errors
  Idempotent reads retry briefly on a transient network failure or 502/503/504 so a control-plane deploy blip does
  not flash a connection error. Mutations are never retried that way. Client errors that cannot be posted while the
  connection is down wait in memory and flush once it recovers.

  Background:
    Given octocat is a member of the team

  Scenario: A brief GET failure recovers without a connection banner
    Given the team has a project "retry-shop" from "acme/retry-shop"
    When I open the dashboard
    And I see "Continue with GitHub"
    And the next GET to whoami answers 503 once, then succeeds
    And I sign in with GitHub as "octocat"
    Then I see the project "retry-shop"
    And I do not see "check your connection"
    And the connection recovery fits desktop and phone widths

  Scenario: A write is not retried on a transient failure
    Given the team has a project "no-retry" from "acme/no-retry"
    When I open the variables of "no-retry" signed in as "octocat"
    And PUTs to set a variable answer 503 once, then would succeed
    And I set "API_URL" to "https://api.example.com" for production only
    Then I see "restarting"
    And setting a variable was attempted once

  Scenario: A persistent failure buffers the client error and flushes it when connectivity returns
    When I open the dashboard
    And I see "Continue with GitHub"
    And every GET to whoami fails to connect
    And posting client errors fails
    And I sign in with GitHub as "octocat" while the control plane is unreachable
    Then I see "check your connection"
    And a client error is waiting to be posted
    When whoami and client errors recover
    And the browser comes online
    Then the buffered client error was posted to client-errors
    And the connection failure fits desktop and phone widths

  Scenario: A page says that the control plane did not answer when a gateway answers for it with nothing
    Given a gateway answers 502, and no word, for the list of servers
    When I open the servers signed in as "octocat"
    Then I see "the control plane did not answer (502): try again in a moment"
    And the refusal fits desktop and phone widths

  Scenario: A page says that an answer could not be read when a Wi-Fi's sign-in page comes in its place
    Given a Wi-Fi's sign-in page comes in place of the list of servers
    When I open the servers signed in as "octocat"
    Then I see "the control plane's answer (200) could not be read: try again in a moment"
    And I do not see "check your connection"
    And nothing scrolls sideways on a phone
