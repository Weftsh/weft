@browser
Feature: The dashboard: a project's deployments
  A member opens a project and drives its deployments from its page, as `weft deploy`, `weft promote` and
  `weft rollback` do: deploy a branch, watch its build finish, and move production between ready deployments
  without rebuilding. Moving production is marked for a person: a browser agent is left to ask (decision 0042).
  A server's agent is played by the steps, through the agent API, so builds finish when a scenario says.

  Background:
    Given octocat is a member of the team

  Scenario: A member opens a project from the list
    Given the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop"
    Then I see the heading "shop"
    And I see "acme/shop"
    And I see "No deployments yet"

  Scenario: A deploy is building until a server builds it, then serves production
    Given the team has a project "cart" from "acme/cart"
    When I open the project "cart" signed in as "octocat"
    And I deploy the branch "main"
    Then the newest deployment is of "main" and "building"
    When a server builds every waiting deployment
    Then the newest deployment is of "main" and "ready"
    And the newest deployment serves production

  Scenario: Rolling back moves production to the deployment before; promoting moves it on again
    Given the team has a project "till" from "acme/till"
    And "till" has two ready deployments of "main"
    When I open the project "till" signed in as "octocat"
    And I roll back production
    Then the deployment before the newest serves production
    And the API says "till" was rolled back
    When I promote the newest deployment
    Then the newest deployment serves production

  Scenario: An address is shown only on the deployment it opens
    Given the team has a project "stand" from "acme/stand"
    And "stand" has two ready deployments of "main"
    When I open the project "stand" signed in as "octocat"
    Then the newest deployment serves production
    And the newest deployment shows production's address
    And the deployment before the newest shows no address

  Scenario: Moving production waits for a person when a browser agent asks
    Given the team has a project "kiosk" from "acme/kiosk"
    And "kiosk" has two ready deployments of "main"
    When I open the project "kiosk" signed in as "octocat"
    Then every control that moves production is marked for a person to confirm

  Scenario: A branch git could read as an option is refused, and says why
    Given the team has a project "stall" from "acme/stall"
    When I open the project "stall" signed in as "octocat"
    And I deploy the branch "-x"
    Then I see "is not a branch name git allows"
    And the API lists no deployments of "stall"

  Scenario: A project that is not the team's is not found
    When I open the project "nowhere" signed in as "octocat"
    Then I see "no project called nowhere"

  Scenario: The project page reads well for everyone, on a desktop and on a phone
    Given the team has a project "market" from "acme/market"
    And "market" has two ready deployments of "main"
    When I open the project "market" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
