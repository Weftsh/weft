@browser
Feature: The dashboard: the list of projects draws at once and holds still
  The projects are what the page is for, so they are drawn as soon as they are there, and the servers, which only say
  which step a new team is at, are never waited for. The title is first on the page and never moves; a card for a new
  team, or for one whose first app is live, comes in one step with the list, under the title.

  Background:
    Given octocat is a member of the team
    And onboarding guidance is fresh

  Scenario: A team with a live project sees it, and what is worth doing next, before the servers have answered
    Given the dashboard lists 3 live projects and 1 server
    And the "servers list" is slow to come
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the projects page lists 3 projects
    And the title and "New project" stand above "Worth doing next" at desktop and phone widths
    When the "servers list" comes
    Then the projects page lists 3 projects
    And I see "Worth doing next"

  Scenario: A new team sees its four steps before the servers have answered, and which one is next after
    Given the dashboard lists 0 live projects and 0 servers
    And the "servers list" is slow to come
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then I see "No projects yet"
    And the title and "New project" stand above "Get your first app live" at desktop and phone widths
    And no step of the first-run card is marked, and none has a button
    And axe finds nothing wrong at desktop and phone widths
    When the "servers list" comes
    Then the first-run card is at the step "Add your first server"
    And I see "Add a server"

  Scenario: A team that has a server is never told to add its first one
    Given the dashboard lists 0 live projects and 1 server
    And the "servers list" is slow to come
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then no step of the first-run card is marked, and none has a button
    When the "servers list" comes
    Then the first-run card is at the step "Connect GitHub & pick a repo"
    And the "New project" form is closed

  Scenario: Servers that are refused take nothing from the projects
    Given the dashboard lists 0 live projects and 1 server
    And the "servers list" is slow to come
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And the "servers list" is refused, saying "the servers cannot be read"
    Then no step of the first-run card is marked, and none has a button
    And I see "No projects yet"
    And I do not see "the servers cannot be read"

  Scenario: For a team that skipped the card, "No projects yet" waits until it is known whether the form opens
    Given the dashboard lists 0 live projects and 1 server
    And octocat skipped the first-run card in this browser
    And the "servers list" is slow to come
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the projects have answered, and the page still says they are coming
    When the "servers list" comes
    Then the "New project" form is open
    And I see "No projects yet"

  Scenario: Skipping the card before the servers have answered takes nothing else off the page
    Given the dashboard lists 0 live projects and 1 server
    And the "servers list" is slow to come
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then I see "No projects yet"
    When I skip first-run onboarding
    Then I see "No projects yet"
    And I do not see "Loading projects…"
    When the "servers list" comes
    Then the "New project" form is open
    And I see "No projects yet"

  Scenario: A team that skipped the card sees "No projects yet" once the servers are refused
    Given the dashboard lists 0 live projects and 1 server
    And octocat skipped the first-run card in this browser
    And the "servers list" is slow to come
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the projects have answered, and the page still says they are coming
    When the "servers list" is refused, saying "the servers cannot be read"
    Then I see "No projects yet"
    And the "New project" form is closed

  Scenario: A team that skipped the card waits 10 seconds for the servers, and no longer
    Given the page's timers run as the scenario says
    And the dashboard lists 0 live projects and 1 server
    And octocat skipped the first-run card in this browser
    And the "servers list" is slow to come
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the projects have answered, and the page still says they are coming
    When 11 seconds pass
    Then I see "No projects yet"
    And the "New project" form is closed

  Scenario Outline: Nothing jumps as the answers come: <projects> live projects, <servers> servers, the <late> late
    Given the dashboard lists <projects> live projects and <servers> servers
    When I sign in as "octocat" and open the projects at desktop and phone widths, the "<late>" coming last
    Then nothing on the page jumped

    Examples:
      | projects | servers | late     |
      | 3        | 1       | servers  |
      | 3        | 1       | projects |
      | 0        | 0       | servers  |
      | 0        | 0       | projects |
      | 0        | 1       | servers  |

  Scenario Outline: Nothing jumps for a team that skipped the card, the <late> late
    Given the dashboard lists 0 live projects and 1 server
    And octocat skipped the first-run card in this browser
    When I sign in as "octocat" and open the projects at desktop and phone widths, the "<late>" coming last
    Then nothing on the page jumped

    Examples:
      | late     |
      | servers  |
      | projects |
