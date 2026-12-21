@browser
Feature: The dashboard: an AI agent in the browser
  In a browser that offers WebMCP (`document.modelContext`), the dashboard hands the browser's AI agent the UI
  SDK's three tools: `snapshot` reads the page, `query` finds what is on it, and `act` does a task in one call
  through the same controls a person uses. It never reads a value typed into a secret field, and what moves
  production, removes something, runs other code, costs money or gives access stays a person's: the agent is told to
  ask them. A browser without WebMCP loads none of this (decision 0042).

  Background:
    Given octocat is a member of the team

  Scenario: An agent sets a variable in one call
    Given the team has a project "agent-vars" from "acme/vars"
    And a browser that offers WebMCP
    When I open the variables of "agent-vars" signed in as "octocat"
    And the browser's agent sets "Name" to "FROM_AGENT" and "Value" to "agent-typed-secret", then presses "Save variable"
    Then the agent's call succeeded
    And the API has a variable "FROM_AGENT" on "agent-vars"

  Scenario: An agent sees that a secret was typed, never what it was
    Given the team has a project "agent-secret" from "acme/vars"
    And a browser that offers WebMCP
    When I open the variables of "agent-secret" signed in as "octocat"
    And the browser's agent sets "Value" to "agent-typed-secret"
    Then nothing the agent is told holds "agent-typed-secret"
    And the agent reads the field "Value" as "[redacted]"

  Scenario: An agent cannot remove a variable: it is told to ask a person, and the variable stays
    Given the team has a project "agent-keep" with a variable "KEEP_ME"
    And a browser that offers WebMCP
    When I open the variables of "agent-keep" signed in as "octocat"
    And the browser's agent tries to remove "KEEP_ME"
    Then the agent is told a person must do it
    And the API has a variable "KEEP_ME" on "agent-keep"

  Scenario: An agent cannot move production: it is told to ask a person
    Given the team has a project "agent-prod" from "acme/prod"
    And "agent-prod" has two ready deployments of "main"
    And a browser that offers WebMCP
    When I open the project "agent-prod" signed in as "octocat"
    And the browser's agent presses "Roll back"
    Then the agent is told a person must do it
    And the newest deployment serves production
    When the browser's agent asks to deploy the branch "main"
    Then the agent is told a person must do it
    When the browser's agent asks to deploy the branch "feat/x"
    Then the agent's call succeeded
    And the API has 2 deployments of "main" and 1 of "feat/x" on "agent-prod"

  Scenario: An agent cannot add someone to the team, whatever it read: it is told to ask a person
    Given a browser that offers WebMCP
    When I open the team's members signed in as "octocat"
    And the browser's agent tries to add "mallory" to the team
    Then the agent is told a person must do it
    And the API does not list "mallory" as a member

  Scenario: A browser without WebMCP loads none of the agent's code
    Given the team has a project "agent-none" from "acme/vars"
    When I open the variables of "agent-none" signed in as "octocat"
    Then the page loaded no code for a browser's agent
