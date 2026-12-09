@browser
Feature: The dashboard: an AI agent that drives a browser of its own
  An agent that drives a browser of its own (agent-browser, or any agent that reads the page's accessibility tree)
  is shown each control by its role and its name, and acts on the one it picks. So every control on every page has a
  name, two that do different things never share one, and two links with one name lead to one place: every page the
  features check with axe is checked for this too, at desktop and phone widths (decision 0165).

  Background:
    Given octocat is a member of the team

  Scenario: An agent reading the page sets a variable
    Given the team has a project "reader-vars" from "acme/vars"
    When I open the variables of "reader-vars" signed in as "octocat"
    And a browser agent reading the page fills the textbox "Name" with "FROM_READER"
    And a browser agent reading the page fills the textbox "Value" with "reader-typed"
    And a browser agent reading the page presses the button "Save variable"
    Then the API has a variable "FROM_READER" on "reader-vars"

  Scenario: An agent reading the page promotes the deployment it was asked for, by its id
    Given the team has a project "reader-prod" from "acme/prod"
    And "reader-prod" has two ready deployments of "main"
    When I open the project "reader-prod" signed in as "octocat"
    And a browser agent reading the page promotes the deployment of "reader-prod" before the newest
    Then the deployment before the newest serves production
