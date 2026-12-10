@browser
Feature: The dashboard: private networks between a team's projects
  Projects in one network reach each other at http://<project>.internal, and no other app reaches them that way
  (decision 0167). From the Networks page, which the list of projects and each project's Access tab lead to, a member
  makes a network, puts projects in it and takes them out, says whether a preview with no partner of its own branch
  reaches the other project's production, and deletes it, as `weft networks` does. Each change reaches who may call
  whom at once, so a browser agent leaves every button that makes one to a person.

  Background:
    Given octocat is a member of the team

  Scenario: A member makes a network and puts two projects in it, which then reach each other
    Given the team has a project "net-front" from "acme/front"
    And the team has a project "net-back" from "acme/back"
    When I open the networks signed in as "octocat"
    And I make the network "net-shop"
    Then the network "net-shop" says "net-shop holds no projects."
    When I put "net-front" in "net-shop"
    Then the network "net-shop" says "net-shop holds net-front alone: add another for it to reach."
    When I put "net-back" in "net-shop"
    Then the network "net-shop" says "net-shop holds net-back and net-front: each reaches the others at http://<project>.internal."
    And the API says "net-shop" holds "net-back, net-front"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The list of projects and a project's Access tab lead to its networks
    Given the team has a network "net-tab" holding "net-tab-a" and "net-tab-b"
    When I open the access of "net-tab-a" signed in as "octocat"
    Then I see "In net-tab, with net-tab-b: they reach each other at http://<project>.internal."
    When I follow "See networks"
    Then the network "net-tab" says "net-tab holds net-tab-a and net-tab-b"
    When I open the dashboard
    Then the list of projects leads to the networks

  Scenario: Letting previews reach production, taking a project out, and deleting a network are left to a person
    Given the team has a network "net-gone" holding "net-gone-a" and "net-gone-b"
    When I open the networks signed in as "octocat"
    Then the network "net-gone" says "Previews reach only the same branch's previews."
    And every button that changes "net-gone" at once is marked for a person to confirm
    When I let the previews of "net-gone" reach production
    Then the network "net-gone" says "Previews reach the same branch's previews, and production where a project has none."
    And the API says previews in "net-gone" reach production
    When I take "net-gone-a" out of "net-gone"
    Then the network "net-gone" says "net-gone holds net-gone-b alone: add another for it to reach."
    When I start deleting the network "net-gone"
    Then deleting stays shut until "net-gone" is typed
    And deleting is marked for a person to confirm
    When I type "net-gone" and delete it
    Then the network "net-gone" is gone from the page
    And the API has no network "net-gone"
