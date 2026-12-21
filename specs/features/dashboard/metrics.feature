@browser
Feature: The dashboard: a project's metrics
  A member sees how a project's apps are doing, as `weft metrics` reads it: how many requests they answered and
  how, how long the slowest answers took, and what they held of the server, over the last hour, six hours or day.
  The minutes a server sends while the page is open show up without reloading (decision 0054). Each server's router
  keeps two weeks of what it counted, with the busiest routes and the slowest requests, and the page reads it from
  the router itself, as `weft metrics --full` does (decision 0099).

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
    When I look back over "14 days"
    Then I see "No server runs metrics-none yet, so none keeps what its router counted"

  Scenario: Below the charts, the busiest routes and the slowest requests, from the server's router
    Given the server counted 120 requests to "metrics-routes" a minute ago, 3 answered 500 and 5 answered 404, the slowest in 42 ms
    And the server's router kept 90 requests to "/orders/:id" and 30 to "/" in the last hour, the slowest "GET /orders/1234" in 640 ms
    When I open the metrics of "metrics-routes" signed in as "octocat"
    Then the busiest routes are "/orders/:id" with 90 requests and "/" with 30
    And the slowest request is "GET /orders/1234", which took "640 ms"
    And the page asked the server's router for the last 60 minutes

  Scenario: Looking back two weeks reads what the server keeps, and the address keeps it
    Given the server counted 7 requests to "metrics-fortnight" a minute ago
    And the server's router kept 900 requests ten days ago
    When I open the metrics of "metrics-fortnight" signed in as "octocat"
    And I look back over "7 days"
    Then I see "Nothing counted for metrics-fortnight in the last 7 days"
    And I see "weft metrics metrics-fortnight --full --minutes 10080"
    When I look back over "14 days"
    Then the figures say "900" requests
    And the page asked the server's router for the last 20160 minutes
    And after a reload the figures still say "900" requests

  Scenario: A server whose router does not answer is named
    Given the server counted 7 requests to "metrics-unreachable" a minute ago
    And the server's router does not answer
    When I open the metrics of "metrics-unreachable" signed in as "octocat"
    Then the figures say "7" requests
    And I see "Left out of the busiest routes and slowest requests: srv_browser (its router did not answer)"
    When I look back over "7 days"
    Then I see "Left out of what is shown: srv_browser (its router did not answer)"

  Scenario: The metrics page reads well for everyone, on a desktop and on a phone
    Given the server counted 120 requests to "metrics-read" a minute ago, 3 answered 500 and 5 answered 404, the slowest in 42 ms
    And the server's router kept 90 requests to "/orders/:id" and 30 to "/" in the last hour, the slowest "GET /orders/1234" in 640 ms
    When I open the metrics of "metrics-read" signed in as "octocat"
    And I open every minute's table
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: Slowest bars, busiest share and p50 → p95 ranges stay calm on every width in light and dark
    Given the server counted 120 requests to "metrics-calm" a minute ago, 3 answered 500 and 5 answered 404, the slowest in 42 ms
    And the server's router kept a rich hour for the metrics upgrades
    When I open the metrics of "metrics-calm" signed in as "octocat"
    Then the slowest request is "GET /orders/1234", which took "640 ms"
    And the busiest routes are "/orders/:id" with 120 requests and "/" with 80
    And the metrics upgrades stay calm at desktop and phone widths in light and dark
