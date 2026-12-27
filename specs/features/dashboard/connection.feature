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

  Scenario: A page that was refused what it shows reads it again once "Try again" is pressed
    Given the team has a project "again-shop" from "acme/again-shop"
    And the page's timers run as the scenario says
    And the "variables list" is slow to come
    When I open the variables of "again-shop" signed in as "octocat", and they are still coming
    And the "variables list" is refused, saying "the database did not answer"
    Then I see "the database did not answer"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I press "Try again to read the variables"
    Then the button says "Trying again…" while Weft works
    And the button that says "Trying again…" cannot be pressed again
    When the "variables list" is refused, saying "the database did not answer"
    Then "the database did not answer" is on the page once
    When I press "Try again to read the variables"
    And the "variables list" comes
    Then I see "No variables yet"
    And I do not see "Try again"

  Scenario: The first lines of a log that were refused are read again once "Try again" is pressed, and then followed
    Given the team has a project "again-logs" whose "web" process printed "booting" then "ready"
    And the page's timers run as the scenario says
    And the "first lines of the log" are slow to come
    When I open the logs of "again-logs" signed in as "octocat", and they are still coming
    And the "first lines of the log" are refused, saying "the database did not answer"
    And I press "Try again to read the logs"
    And the "first lines of the log" come
    Then I see the log line "ready" from "web"
    And I do not see "Try again"

  Scenario: A page that trying again cannot mend does not offer to
    When I open the project "not-there" signed in as "octocat"
    Then I see "no project"
    And I do not see "Try again"

  Scenario: The pages beside a project offer to read again what they are made of
    Given the page's timers run as the scenario says
    When I open the dashboard signed in as "octocat"
    Then each page whose own read is refused reads it again in place, once asked to:
      | page          | read                     | button       |
      | /             | /v1/projects             | the projects |
      | /servers/     | /v1/servers              | the servers  |
      | /servers/     | /v1/storage              | the storage  |
      | /networks/    | /v1/networks             | the networks |
      | /marketplace/ | /v1/marketplace/catalog  | the catalog  |
      | /marketplace/ | /v1/marketplace/services | the services |

  Scenario: A project and its tabs offer to read again what they are made of
    Given the team has a project "again-all" from "acme/again-all"
    And the page's timers run as the scenario says
    When I open the project "again-all" signed in as "octocat"
    Then each page whose own read is refused reads it again in place, once asked to:
      | page                                           | read                                | button              |
      | /project/?name=again-all                       | /v1/projects/again-all              | again-all           |
      | /project/?name=again-all                       | /v1/projects/again-all/deployments  | the deployments     |
      | /project/?name=again-all&tab=domains           | /v1/projects/again-all/domains      | the domains         |
      | /project/?name=again-all&tab=metrics           | /v1/projects/again-all/metrics      | the metrics         |
      | /project/?name=again-all&tab=metrics&hours=336 | /v1/projects/again-all/metrics/full | the metrics         |
      | /project/?name=again-all&tab=jobs              | /v1/projects/again-all/jobs         | the jobs            |
      | /project/?name=again-all&tab=access            | /v1/projects/again-all/access       | the access settings |

  Scenario: The team's tabs offer to read again what they are made of
    Given the page's timers run as the scenario says
    When I open the team's members signed in as "octocat"
    Then each page whose own read is refused reads it again in place, once asked to:
      | page                | read                | button                   |
      | /team/              | /v1/members         | the members              |
      | /team/?tab=tokens   | /v1/tokens          | the tokens               |
      | /team/?tab=activity | /v1/activity        | the activity log         |
      | /team/?tab=alerts   | /v1/alerts          | the alert addresses      |
      | /team/?tab=alerts   | /v1/alerts/settings | the uptime mail defaults |
      | /team/?tab=webhooks | /v1/hooks           | the webhooks             |
      | /team/?tab=storage  | /v1/storage         | the storage              |

  Scenario: The plan and the referrals offer to be read again too
    Given the page's timers run as the scenario says
    When I open the plan where the control plane bills, signed in as "again-pat"
    Then each page whose own read is refused reads it again in place, once asked to:
      | page                 | read          | button        |
      | /team/?tab=plan      | /v1/billing   | the plan      |
      | /team/?tab=referrals | /v1/referrals | the referrals |
