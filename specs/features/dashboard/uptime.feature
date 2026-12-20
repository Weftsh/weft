@browser
Feature: The dashboard: whether production is up
  Beside production's address, a project's page says whether Weft's checks from outside find it up, and since when
  it has been down (decision 0055), as `weft uptime` reads it. Weft checks once a minute, so a scenario that needs a
  check gives the page the control plane's answer rather than wait a minute for one.

  Background:
    Given octocat is a member of the team

  Scenario: A production that answers says it is up
    Given the team has a project "uptime-up" from "acme/uptime-up"
    And "uptime-up" has two ready deployments of "main"
    And Weft's checks find "uptime-up" up
    When I open the project "uptime-up" signed in as "octocat"
    Then beside production's address I see "Up"

  Scenario: A production that stopped answering says since when, and what the checks find
    Given the team has a project "uptime-down" from "acme/uptime-down"
    And "uptime-down" has two ready deployments of "main"
    And Weft's checks have found "uptime-down" down since 14:02 with "502"
    When I open the project "uptime-down" signed in as "octocat"
    Then beside production's address I see "Down for"
    And pointing at it says "Production is down: checks find 502"

  Scenario: A production not checked yet, or a project with none, says nothing of it
    Given the team has a project "uptime-new" from "acme/uptime-new"
    And "uptime-new" has two ready deployments of "main"
    And Weft has not checked "uptime-new" yet
    And the team has a project "uptime-none" from "acme/uptime-none"
    When I open the project "uptime-new" signed in as "octocat"
    Then beside production's address I see nothing of uptime
    When I go back to the projects
    And I open the project "uptime-none"
    Then I see "Not in production yet"

  Scenario: Whether production is up reads well for everyone, on a desktop and on a phone
    Given the team has a project "uptime-read" from "acme/uptime-read"
    And "uptime-read" has two ready deployments of "main"
    And Weft's checks have found "uptime-read" down since 14:02 with "502"
    When I open the project "uptime-read" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A production that is down says how long, and opening it says since when in the reader's time zone and why
    Given octocat is a member of the team
    And the team has a project "uptime-why" from "acme/uptime-why"
    And "uptime-why" has two ready deployments of "main"
    And Weft's checks have found "uptime-why" down for 7 minutes with "could not connect: received fatal alert: AccessDenied"
    When I open the project "uptime-why" signed in as "octocat"
    Then beside production's address I see "Down for 7m"
    And the reason it is down is not shown until asked
    When I open why it is down
    Then the reason it is down says "checks find could not connect: received fatal alert: AccessDenied" and since when in this browser's time zone
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
