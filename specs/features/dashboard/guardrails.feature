@browser
Feature: Dashboard UI and API guardrails
  Permanent Playwright gates so raw browser-default buttons, controls that lost their look, broken live APIs,
  console errors, sideways scroll and centre-aligned picker rows cannot ship on app.weft.sh (WEF-84).

  Scenario: Signed-in surfaces keep intentional buttons, clean APIs, alignment and no overflow
    Given octocat is a member of the team
    And a server is connected
    And the team has a project "guard" from "acme/guard"
    When I open each dashboard surface under the guardrails signed in as "octocat"
    Then no visible button uses the browser's default face
    And every button, checkbox and radio button is drawn as its own classes say
    And no page request answered 4xx or 5xx
    And the console held no error and no page threw
    And no page scrolls sideways at the guardrail widths
    And list and picker rows stay left-aligned

  Scenario: A confirm dialog with a long URL subject does not overflow at phone width
    Given octocat is a member of the team
    And the team has a webhook "https://hooks.example.com/weft/with/a/very/long/path/that-must-wrap-at-phone-width" for "deploy.succeeded"
    When I open a remove confirm for that long webhook URL at 375px signed in as "octocat"
    Then the open confirm dialog and the page do not scroll sideways
