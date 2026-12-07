@browser
Feature: The dashboard: a project's variables
  A member sets and removes a project's environment variables from its page, as `weft env set` and `weft env unset`
  do, deploying again what each environment runs so the change takes effect (decision 0109). A value goes in and is
  never shown again: the page lists names and where each applies, says what a change deployed again, and says when
  production runs a deploy made before a variable was set, since a deploy keeps the variables it was built with.
  Removing a variable cannot be undone, so it asks for the variable's name to be typed, and a browser agent leaves
  it to a person (decision 0042).

  Background:
    Given octocat is a member of the team

  Scenario: A member sets a variable for production only, and the page never shows its value
    Given the team has a project "vars" from "acme/vars"
    When I open the variables of "vars" signed in as "octocat"
    And I set "API_URL" to "https://api.example.com" for production only
    Then I see the variable "API_URL" set for "production" only
    And the page does not show "https://api.example.com"
    And the API has "API_URL" on "vars" for production only

  Scenario: A variable set since production's deploy says production does not have it yet
    Given the team has a project "vars-late" from "acme/vars"
    And "vars-late" has two ready deployments of "main"
    And the team has a project "vars-late" with a variable "LATE_KEY"
    When I open the variables of "vars-late" signed in as "octocat"
    Then the variable "LATE_KEY" says "Production does not have it yet"
    When "vars-late" deploys "main" again, and it is built
    And I reload the page
    Then the variable "LATE_KEY" no longer says "Production does not have it yet"

  Scenario: Removing a variable asks for its name to be typed, and then it is gone
    Given the team has a project "vars-gone" with a variable "OLD_KEY"
    When I open the variables of "vars-gone" signed in as "octocat"
    And I start removing "OLD_KEY"
    Then removing stays shut until "OLD_KEY" is typed
    When I type "OLD_KEY" and remove it
    Then I see "No variables yet"
    And the API has no variable "OLD_KEY" on "vars-gone"

  Scenario: A name that cannot be a variable's is refused, and says why
    Given the team has a project "vars-bad" from "acme/vars"
    When I open the variables of "vars-bad" signed in as "octocat"
    And I set "9LIVES" to "x" for production only
    Then I see "is not a variable name"
    And the refusal shows "9LIVES" as code, as the API wrote it between backticks

  Scenario: A browser agent cannot read a value typed in, nor remove a variable without a person
    Given the team has a project "vars-agent" with a variable "TOKEN"
    When I open the variables of "vars-agent" signed in as "octocat"
    Then the value field is marked secret for browser agents
    And I start removing "TOKEN"
    And removing is marked for a person to confirm

  Scenario: The variables page reads well for everyone, on a desktop and on a phone
    Given the team has a project "vars-read" with a variable "DATABASE_URL"
    When I open the variables of "vars-read" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
