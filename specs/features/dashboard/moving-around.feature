@browser
Feature: The dashboard: moving between its pages
  A member moves between the projects, a project's tabs, the servers and the team without the page loading again,
  and a page they have seen shows what it showed at once, then catches up with what changed (decision 0042, "Fast
  by construction").

  Scenario: From the projects to a project and through its tabs, the page never loads again
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop" from the list
    And I open its "Variables" tab
    And I open its "Domains" tab
    And I go back to the projects
    Then the page never loaded again
    And the browser's back button shows the domains of "shop"

  Scenario: A page seen before shows at once, then catches up with what changed
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    And the page's timers run as the scenario says
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop" from the list
    And the team gets a project "blog" from "acme/blog" while the API is slow to answer
    # Back within a second of the last answer being asked for, the page takes that one as it is.
    And 2 seconds pass
    And I go back to the projects
    Then I see the project "shop" before the API has answered
    And then I see the project "blog"

  Scenario: Moved to another team, I am not shown the first one's projects
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop" from the list
    And the control plane next says I am on another team, whose projects are slow to come
    And I go back to the projects
    Then I am not shown the project "shop" once I am on the other team

  Scenario: A link opened in a new tab is still a link
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop" from the list in a new tab
    Then the new tab shows the deployments of "shop"
    And this tab still shows the projects
