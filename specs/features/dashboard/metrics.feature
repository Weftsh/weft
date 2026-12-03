@browser
Feature: The dashboard: a project's metrics
  A member sees how a project's apps are doing, as `weft metrics` reads it: how many requests they answered and
  how, how long the slowest answers took, and what they held of the server, over the last hour, six hours or day.
  The minutes a server sends while the page is open show up without reloading (decision 0054).

  Background:
    Given octocat is a member of the team

  Scenario: A member sees what a project's apps answered in the last hour
    Given the server counted 120 requests to "metrics" a minute ago, 3 answered 500 and 5 answered 404, the slowest in 42 ms
    When I open the metrics of "metrics" signed in as "octocat"
    Then the figures say "120" requests, "2.5%" server errors and "42 ms" for the slowest minute
    And every minute's table shows a minute of 120 requests, 5 of them 4xx and 3 5xx

  Scenario: Looking further back counts what the last hour leaves out, and the address keeps it
    Given the server counted 50 requests to "metrics-day" three hours ago
    And the server counted 7 requests to "metrics-day" a minute ago
    When I open the metrics of "metrics-day" signed in as "octocat"
    Then the figures say "7" requests
    When I look back over "24 hours"
    Then the figures say "57" requests
    And after a reload the figures still say "57" requests

  Scenario: Minutes the server sends while the page is open show up without reloading
    Given the server counted 10 requests to "metrics-live" a minute ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-live" signed in as "octocat"
    And the server counts 30 requests to "metrics-live" this minute
    Then once the page reads again the figures say "40" requests

  Scenario: A project with nothing counted says so, and how the CLI reads the same
    Given the team has a project "metrics-none" from "acme/metrics"
    When I open the metrics of "metrics-none" signed in as "octocat"
    Then I see "Nothing counted for metrics-none in the last hour"
    And I see "weft metrics metrics-none"

  Scenario: The metrics page reads well for everyone, on a desktop and on a phone
    Given the server counted 120 requests to "metrics-read" a minute ago, 3 answered 500 and 5 answered 404, the slowest in 42 ms
    When I open the metrics of "metrics-read" signed in as "octocat"
    And I open every minute's table
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
