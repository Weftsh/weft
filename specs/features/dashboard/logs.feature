@browser
Feature: The dashboard: a project's logs
  A member reads what a project's processes printed, every process in one stream, as `weft logs` shows it, and
  sees new lines arrive without reloading. Pausing holds the view still while they read; resuming catches up on
  what was printed in the meantime (decision 0042). What the stream has let go of is in the whole log, which each
  server's router answers to a link that lasts five minutes (decision 0085).

  Background:
    Given octocat is a member of the team

  Scenario: A member reads a project's logs, oldest at the top
    Given the team has a project "logs" whose "web" process printed "booting" then "listening on 3000"
    When I open the logs of "logs" signed in as "octocat"
    Then I see the log lines "booting" then "listening on 3000", from "web"

  Scenario: A line printed while the page is open shows up without reloading
    Given the team has a project "logs-follow" whose "web" process printed "booting" then "ready"
    When I open the logs of "logs-follow" signed in as "octocat"
    And its "cron" process prints "GET /api/tick answered 200"
    Then I see the log line "GET /api/tick answered 200" from "cron"

  Scenario: Pausing holds the view still, and resuming catches up
    Given the team has a project "logs-pause" whose "web" process printed "booting" then "ready"
    And the page's timers run as the scenario says
    When I open the logs of "logs-pause" signed in as "octocat"
    And I pause the logs
    And its "web" process prints "printed while paused"
    Then the logs do not show "printed while paused" however long the page waits
    When I resume the logs
    Then I see the log line "printed while paused" from "web"

  Scenario: Whoever comes back to logs whose first read never ended has them read again
    Given the team has a project "logs-stalled" whose "web" process printed "booting" then "ready"
    And the first read of the logs never ends
    When I open the logs of "logs-stalled" signed in as "octocat", and they are still coming
    And I open its "Deployments" tab
    And I open its "Logs" tab
    Then I see the log line "ready" from "web"

  Scenario: Whoever waits a minute for the first lines is told that they do not come
    Given the team has a project "logs-waited" whose "web" process printed "booting" then "ready"
    And the page's timers run as the scenario says
    And the first read of the logs never ends
    When I open the logs of "logs-waited" signed in as "octocat", and they are still coming
    And 61 seconds pass
    Then I see "the control plane did not answer"

  Scenario: A project that has printed nothing says so, and how the CLI reads the same
    Given the team has a project "logs-none" from "acme/logs"
    When I open the logs of "logs-none" signed in as "octocat"
    Then I see "Nothing printed yet"
    And I see "weft logs logs-none"

  Scenario: Lines Weft writes to itself for a deploy's steps are left out, also those that arrive while the page follows
    Given the team has a project "logs-steps" whose "build" process printed "weft:progress step=build done" then "docs: weft:progress is a word of Weft's"
    When I open the logs of "logs-steps" signed in as "octocat"
    Then the logs show "docs: weft:progress is a word of Weft's" and no other line
    When its "build" process prints "weft:progress step=health sub=Waiting on 24668 retry=1 reason=not listening yet"
    And its "web" process prints "listening on 24668"
    Then the logs show "docs: weft:progress is a word of Weft's", then "listening on 24668", and no other line

  Scenario: A project whose only lines are those Weft writes to itself has printed nothing yet
    Given the team has a project "logs-only-steps" whose "build" process printed "weft:progress step=clone" then "weft:progress step=clone done"
    When I open the logs of "logs-only-steps" signed in as "octocat"
    Then I see "Nothing printed yet"
    When its "web" process prints "booting"
    Then the logs show "booting" and no other line

  Scenario: The whole log opens from the server that keeps it, in a tab of its own
    Given the team has a project "logs-whole" whose "web" process printed "booting" then "ready"
    And "logs-whole" has two ready deployments of "main"
    When I open the logs of "logs-whole" signed in as "octocat"
    And I ask for the whole log
    Then a link opens the whole log of "logs-whole" from its production address, in a tab of its own

  Scenario: A project no server runs yet has no whole log, and says so
    Given the team has a project "logs-unrun" from "acme/logs"
    When I open the logs of "logs-unrun" signed in as "octocat"
    And I ask for the whole log
    Then I see "No server runs logs-unrun yet, so none keeps a whole log."

  Scenario: The logs page reads well for everyone, on a desktop and on a phone
    Given the team has a project "logs-read" whose "web" process printed "booting" then "a-line-with-no-spaces-in-it-that-is-longer-than-a-phone-is-wide-and-must-wrap-rather-than-scroll"
    When I open the logs of "logs-read" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
