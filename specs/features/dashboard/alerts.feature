@browser
Feature: The dashboard: where a team's alerts are mailed
  Where the control plane mails alerts (decision 0100), the Team page has an Alerts tab that does what `weft alerts`
  does: a member names an address, which is mailed a link and gets nothing until someone opens it and presses
  Confirm, and removes one. A control plane with no mail relay, as a self-hosted one that names none, has no Alerts
  tab: its alerts are in the activity log alone.

  Background:
    Given octocat is a member of the team

  Scenario: An address named on the page gets nothing until the link mailed to it is confirmed
    When I open the team's alerts signed in as "octocat"
    And I name "ops@example.test" for the team's alerts
    Then I see "ops@example.test will get alerts once it confirms: a link is on its way, which works for a day."
    And the addresses list has "ops@example.test" waiting
    And the API lists "ops@example.test" for alerts, waiting
    When I open the link mailed to "ops@example.test" and press Confirm
    Then I see "ops@example.test gets the alerts of the Weft team"
    When I go back to the team's alerts
    Then the addresses list has "ops@example.test" confirmed

  Scenario: Removing an address asks for it to be typed, and then the API names it no more
    Given "oncall@example.test" is named for the team's alerts
    When I open the team's alerts signed in as "octocat"
    And I start removing "oncall@example.test"
    Then removing stays shut until "oncall@example.test" is typed
    When I type "oncall@example.test" and remove it
    Then I see "Removed oncall@example.test: no more alerts are mailed there."
    And the API does not list "oncall@example.test" for alerts

  Scenario: A control plane with no mail relay has no Alerts tab
    When I open the plan where the control plane bills, signed in as "alerts-unmailed"
    Then the team's tabs are "Members, Tokens, Webhooks, Activity, Storage, Plan, Referrals"

  Scenario: The Alerts tab reads well at desktop and phone widths
    Given "looks@example.test" is named for the team's alerts
    When I open the team's alerts signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
