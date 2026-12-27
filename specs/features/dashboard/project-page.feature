@browser
Feature: The dashboard: a project's page before the project's answer
  Which project a page shows, and which of its tabs, is in the address. So the page shows both at once, and does not
  wait for the project's own answer: a member reads where they are and moves on to another tab meanwhile, and what
  is there stays where it is when the answer comes (decision 0042, "Fast by construction").

  Background:
    Given octocat is a member of the team

  Scenario: The name and the tabs are there before the project's answer, and the tabs work
    Given the team has a project "early" from "acme/early"
    And the "project" is slow to come
    When I open the project "early" signed in as "octocat", and it is still coming
    Then I see the heading "early"
    And the page leads back to the projects
    And the open tab is "Deployments"
    And one line says that "early" loads, which no screen reader is interrupted for
    And the tabs are "Deployments, Variables, Domains, Logs, Metrics, Access, Settings"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I move to the tab "Variables"
    Then the open tab is "Variables"
    And one line says that "early" loads, which no screen reader is interrupted for
    And the page has asked for the "project" once
    When the "project" comes
    Then I see "acme/early"
    And I see "No variables yet"
    And I do not see "Loading early…"
    And the page has asked for the "project" once

  Scenario: The Jobs tab joins the row before the project's answer, once the project has a job
    Given the team has a project "early-jobs" from "acme/early-jobs"
    And "early-jobs" has two ready deployments of "main"
    And "early-jobs" queued a job for "/api/email" with "to=ada"
    And the "project" is slow to come
    And the "jobs list" is slow to come
    When I open the project "early-jobs" signed in as "octocat", and it is still coming
    Then the tabs are "Deployments, Variables, Domains, Logs, Metrics, Access, Settings"
    When the "jobs list" comes
    Then the tabs are "Deployments, Variables, Domains, Logs, Metrics, Jobs, Access, Settings"
    And one line says that "early-jobs" loads, which no screen reader is interrupted for

  Scenario: The Jobs tab is there at once when the address names it
    Given the team has a project "early-none" from "acme/early-none"
    And the "project" is slow to come
    And the "jobs list" is slow to come
    When I open the "jobs" tab of "early-none" signed in as "octocat", and it is still coming
    Then the open tab is "Jobs"

  Scenario: The name and the tabs go when the project is refused
    Given the "project" is slow to come
    When I open the project "nowhere" signed in as "octocat", and it is still coming
    Then I see the heading "nowhere"
    When the "project" comes
    Then I see "no project called nowhere"
    And the page shows neither the name "nowhere" nor its tabs

  Scenario: A project seen before shows its last answer at once, not that it loads
    Given the team has a project "early-seen" from "acme/early-seen"
    And the page's timers run as the scenario says
    When I open the project "early-seen" signed in as "octocat"
    And I go back to the projects
    # An answer asked for less than a second before is still the page's own (decision 0042), and it asks for none.
    And 2 seconds pass
    Given the "project" is slow to come
    When I open the project "early-seen" from the list
    Then the page asks for the "project"
    And I see "acme/early-seen"
    And I do not see "Loading early-seen…"

  Scenario: An address that names no project a team could have draws nothing of it
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I follow an address that names the project "Call 555-0100 now"
    Then I see "Say which project: /project/?name=…"
    And the page shows neither the name "Call 555-0100 now" nor its tabs

  Scenario Outline: What is there stays where it is when the answer comes, at <width> pixels
    Given the team has a project "steady-<width>" from "acme/steady"
    And "steady-<width>" has two ready deployments of "main"
    And the window is <width> pixels wide
    And the "project" is slow to come
    And the "deployments list" is slow to come
    When I open the project "steady-<width>" signed in as "octocat", and it is still coming
    And the "project" comes
    Then I see "Loading deployments…"
    When the "deployments list" comes
    Then the line under the name takes at least <lines> lines
    And nothing on the page has jumped since it was first drawn

    Examples:
      | width | lines |
      | 1280  | 1     |
      | 375   | 3     |

  Scenario Outline: No tab jumps when the project's answer comes, at <width> pixels
    Given the team has a project "tabs-<width>" from "acme/a-repository-with-a-long-name" in "apps/storefront/web"
    And the project "tabs-<width>" is deployed
    And the window is <width> pixels wide
    When I open the project "tabs-<width>" signed in as "octocat"
    Then no tab of "tabs-<width>" jumps when the project comes late

    Examples:
      | width |
      | 1280  |
      | 375   |

  Scenario Outline: No tab jumps when the answer says the project was taken down, at <width> pixels
    Given the team has a project "gone-<width>" from "acme/gone"
    And the operator took "gone-<width>" down for "phishing"
    And the window is <width> pixels wide
    When I open the project "gone-<width>" signed in as "octocat"
    Then no tab of "gone-<width>" jumps when the project comes late

    Examples:
      | width |
      | 1280  |
      | 375   |

  Scenario Outline: No tab jumps when its code and answers come after the project, the <first> first, at <width> by <height> pixels
    Given the team has a project "new-<first>-<width>-<height>" from "acme/new"
    And the window is <width> by <height> pixels
    When I open the project "new-<first>-<width>-<height>" signed in as "octocat"
    Then no tab of "new-<first>-<width>-<height>" jumps when its code and answers come one by one after the project, the <first> first

    Examples:
      | width | height | first   |
      | 1280  | 844    | code    |
      | 1280  | 844    | answers |
      | 375   | 844    | code    |
      | 375   | 844    | answers |
      | 375   | 667    | answers |
