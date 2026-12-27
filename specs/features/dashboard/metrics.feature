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

  Scenario: Under the memory, the fullest instance of production beside its limit, and the CPU apart
    Given the server found "metrics-fullest"'s fullest preview at 200 of 256 MB a minute ago
    And the server found "metrics-fullest"'s fullest production instance at 84 of 512 MB a minute ago
    When I open the metrics of "metrics-fullest" signed in as "octocat"
    Then under "Memory" the figures note "fullest instance 84 of 512 MB"
    And the figures say "240 ms" of CPU
    And under "CPU" the figures note "used in the last hour"

  Scenario: Where only previews were measured, the fullest of them is named as one
    Given the server found "metrics-preview"'s fullest preview at 61 of 256 MB a minute ago
    When I open the metrics of "metrics-preview" signed in as "octocat"
    Then under "Memory" the figures note "fullest preview 61 of 256 MB"

  Scenario: An instance close to its limit is called nearly full, on a desktop and on a phone
    Given the server found "metrics-full"'s fullest production instance at 470 of 512 MB a minute ago
    When I open the metrics of "metrics-full" signed in as "octocat"
    Then under "Memory" the figures warn "fullest instance 470 of 512 MB, nearly full"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: Minutes from a server that does not tell its fullest instance show as before
    Given the server counted 10 requests to "metrics-untold" a minute ago
    When I open the metrics of "metrics-untold" signed in as "octocat"
    Then under "Memory" the figures note "latest"
    And the figures say "120 ms" of CPU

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

  Scenario: Metrics slow to come say so, are asked for once, and are shown when they come
    Given the server counted 10 requests to "metrics-slow" a minute ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-slow" signed in as "octocat"
    Given the "metrics" are slow to come
    When I look back over "6 hours"
    Then I see "Loading metrics…"
    When 21 seconds pass
    Then I see "The control plane is slow to answer"
    And I see "Loading metrics…"
    And the page has asked for the "metrics" once
    When the "metrics" come
    Then the figures say "10" requests
    And I do not see "The control plane is slow to answer"

  Scenario: Figures that stop coming stay, and say that they are old and since when, until some come
    Given the server counted 10 requests to "metrics-stale" a minute ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-stale" signed in as "octocat"
    Then the figures say "10" requests
    And the charts go from "1 hour ago" to "now"
    Given the "metrics" are slow to come
    When 21 seconds pass
    And the page asks for the "metrics"
    And 11 seconds pass
    Then I see "The control plane is slow to answer"
    And I am told "These figures are" old, and when it was last read
    And the charts end when "These figures are" said to be last read, and begin at a time too
    When the "metrics" are refused, saying "the database did not answer"
    Then I see "the database did not answer"
    And the figures say "10" requests
    When 21 seconds pass
    And the "metrics" come
    Then I am not told "These figures are" old
    And I do not see "the database did not answer"
    And the charts go from "1 hour ago" to "now"

  Scenario: A refusal that holds a long word wraps on a phone
    Given the server counted 10 requests to "metrics-wrapped" a minute ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-wrapped" signed in as "octocat"
    Given the "metrics" are slow to come
    When 21 seconds pass
    And the "metrics" are refused, saying a word of 200 characters
    Then I see the word of 200 characters
    And nothing scrolls sideways on a phone

  Scenario: What the servers keep stays when the control plane stops giving links to them, and says that it is old
    Given the server counted 7 requests to "metrics-kept" a minute ago
    And the server's router kept 900 requests ten days ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-kept" signed in as "octocat"
    Given the "links to the servers" are slow to come
    When I look back over "14 days"
    And 11 seconds pass
    Then I see "Loading metrics…"
    And I see "The control plane is slow to answer"
    When the "links to the servers" come
    Then the figures say "900" requests
    Given the "links to the servers" are slow to come
    When 61 seconds pass
    And the page asks for the "links to the servers"
    And 50 seconds pass
    Then the page has asked for the "links to the servers" once
    And I am told "These figures are" old, and when it was last read
    When the "links to the servers" are refused, saying "the database did not answer"
    Then I see "the database did not answer"
    And the figures say "900" requests

  Scenario: Links to the servers that never come are given up on after a minute, and asked for again
    Given the server counted 7 requests to "metrics-hung" a minute ago
    And the server's router kept 900 requests ten days ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-hung" signed in as "octocat"
    Given the "links to the servers" are slow to come
    When I look back over "14 days"
    And the page asks for the "links to the servers"
    And 61 seconds pass
    Then I see "the control plane did not answer"
    When 61 seconds pass
    And the "links to the servers" come
    Then the figures say "900" requests
    And I do not see "the control plane did not answer"

  Scenario: A router asked only once the links to the servers came late is not called slow at once
    Given the server counted 7 requests to "metrics-late-links" a minute ago
    And the server's router kept 900 requests ten days ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-late-links" signed in as "octocat"
    Given the "links to the servers" are slow to come
    And the "router's answer" is slow to come
    When I look back over "14 days"
    And 12 seconds pass
    Then I see "The control plane is slow to answer"
    When the "links to the servers" come
    And the page asks for the "router's answer"
    And 5 seconds pass
    Then I do not see "The router of srv_browser is slow to answer"
    When 6 seconds pass
    Then I see "The router of srv_browser is slow to answer"
    When the "router's answer" comes
    Then the figures say "900" requests

  Scenario: One reason why neither the figures nor the routes can be read is said once
    Given the server counted 10 requests to "metrics-once" a minute ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-once" signed in as "octocat"
    Then the figures say "10" requests
    Given the "metrics" are slow to come
    And the "links to the servers" are slow to come
    When 61 seconds pass
    And the "metrics" are refused, saying "the database did not answer"
    And the "links to the servers" are refused, saying "the database did not answer"
    Then "the database did not answer" is on the page once
    And I am told "These figures are" old, and when it was last read

  Scenario: What the servers keep is shown in a browser without AbortSignal.any
    Given my browser is older than "AbortSignal.any"
    And the server counted 7 requests to "metrics-older" a minute ago
    And the server's router kept 900 requests ten days ago
    When I open the metrics of "metrics-older" signed in as "octocat"
    And I look back over "14 days"
    Then the figures say "900" requests

  Scenario: A server whose router never answers is named within a minute, and not the control plane
    Given the server counted 7 requests to "metrics-silent" a minute ago
    And the server's router kept 900 requests ten days ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-silent" signed in as "octocat"
    Given the "router's answer" is slow to come
    When I look back over "14 days"
    And the page asks for the "router's answer"
    And 11 seconds pass
    Then I see "The router of srv_browser is slow to answer"
    And I do not see "The control plane is slow to answer"
    When 50 seconds pass
    Then I see "Left out of what is shown: srv_browser (its router did not answer)"
    When 61 seconds pass
    And the "router's answer" comes
    Then the figures say "900" requests

  Scenario: Servers of which none answered are asked again once "Try again" is pressed
    Given the server counted 7 requests to "metrics-again" a minute ago
    And the page's timers run as the scenario says
    And the server's router does not answer
    When I open the metrics of "metrics-again" signed in as "octocat"
    And I look back over "14 days"
    Then I see "Left out of what is shown: srv_browser (its router did not answer)"
    Given the server's router kept 900 requests ten days ago
    When I press "Try again to read the metrics"
    Then the figures say "900" requests
    And I do not see "Try again"

  Scenario: Figures from a server whose router stops answering stay, and say that they are old
    Given the server counted 7 requests to "metrics-quiet" a minute ago
    And the server's router kept 900 requests ten days ago
    And the page's timers run as the scenario says
    When I open the metrics of "metrics-quiet" signed in as "octocat"
    And I look back over "14 days"
    Then the figures say "900" requests
    Given the server's router does not answer
    When 61 seconds pass
    Then I see "no server answered: srv_browser (its router did not answer)"
    And I am told "These figures are" old, and when it was last read
    And the charts end when "These figures are" said to be last read, and begin on a day before
    And the figures say "900" requests

  Scenario: The metrics page reads well for everyone, on a desktop and on a phone
    Given the server counted 120 requests to "metrics-read" a minute ago, 3 answered 500 and 5 answered 404, the slowest in 42 ms
    And the server's router kept 90 requests to "/orders/:id" and 30 to "/" in the last hour, the slowest "GET /orders/1234" in 640 ms
    When I open the metrics of "metrics-read" signed in as "octocat"
    And I open every minute's table
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And on a phone, "Requests" is drawn on one line
    And on a phone, "Memory" is drawn on one line

  Scenario: Slowest bars, busiest share and p50 → p95 ranges stay calm on every width in light and dark
    Given the server counted 120 requests to "metrics-calm" a minute ago, 3 answered 500 and 5 answered 404, the slowest in 42 ms
    And the server's router kept a rich hour for the metrics upgrades
    When I open the metrics of "metrics-calm" signed in as "octocat"
    Then the slowest request is "GET /orders/1234", which took "640 ms"
    And the busiest routes are "/orders/:id" with 120 requests and "/" with 80
    And the metrics upgrades stay calm at desktop and phone widths in light and dark
