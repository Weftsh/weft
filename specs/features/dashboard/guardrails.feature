@browser
Feature: Dashboard UI and API guardrails
  Permanent Playwright gates so raw browser-default buttons, controls that lost their look, broken live APIs,
  console errors, sideways scroll and centre-aligned picker rows cannot ship on app.weft.sh (WEF-84).

  Background:
    Given octocat is a member of the team
    And a server is connected
    And the team has a project "guard" from "acme/guard"

  # All of them in one scenario were 32 pages in one limit of 30 s (#1358), so the pages, a project's tabs, the team's and
  # the picker of repositories have a scenario each.
  Scenario Outline: Of <pages>, each keeps intentional buttons and clean APIs, and none overflows
    When I open <pages> under the guardrails signed in as "octocat"
    Then no visible button uses the browser's default face
    And every <controls> is drawn as its own classes say
    And no page request answered 4xx or 5xx
    And the console held no error and no page threw
    And no page scrolls sideways at the guardrail widths

    Examples:
      | pages                | controls                          |
      | every page           | button                            |
      | every tab of "guard" | button, checkbox and radio button |
      | every tab of my team | button, checkbox and radio button |

  Scenario: The picker of repositories keeps intentional buttons, clean APIs and alignment
    When I open the picker of repositories under the guardrails signed in as "octocat"
    Then no visible button uses the browser's default face
    And every button is drawn as its own classes say
    And no page request answered 4xx or 5xx
    And the console held no error and no page threw
    And list and picker rows stay left-aligned
