@browser
Feature: The dashboard: uptime alert settings
  Team defaults for production uptime mail (decision 0197) live on the Alerts tab below the address list: how long
  downtime waits before a mail, and whether deploys pause those mails. A project may mute uptime mail, skip recovery
  emails, and override the delay or deploy-pause on its Settings tab, which says the team's own value for those the
  project leaves to the team.

  Background:
    Given octocat is a member of the team

  Scenario: The team sets a downtime delay preset and keeps deploys pausing mail
    When I open the team's alerts signed in as "octocat"
    And I set the team's uptime alert delay to "10 minutes" with pause during deploys "on"
    Then I see "Saved: production-down mail waits 10 minutes of downtime; deploys pause those mails."
    And the API's alert settings wait 600 seconds and pause during deploys
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The team picks a custom downtime delay and turns deploy pause off
    When I open the team's alerts signed in as "octocat"
    And I set the team's uptime alert delay to "7 minutes" with pause during deploys "off"
    Then I see "Saved: production-down mail waits 7 minutes of downtime; deploys do not pause those mails."
    And the API's alert settings wait 420 seconds and do not pause during deploys
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A project mutes uptime alerts on its Settings tab
    Given the team has a project "quiet" from "acme/quiet"
    When I open the settings of "quiet" signed in as "octocat"
    Then the line "Uptime alerts" says "On: production down and back up are mailed."
    When I mute uptime alerts
    Then the line "Uptime alerts" says "Off: production down and back up are not mailed."
    And the API says "quiet" has uptime alerts off
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I unmute uptime alerts
    Then the line "Uptime alerts" says "On: production down and back up are mailed."
    And the API says "quiet" has uptime alerts on

  Scenario: A project turns off recovery emails and overrides the downtime delay
    Given the team has a project "shop" from "acme/shop"
    When I open the settings of "shop" signed in as "octocat"
    Then the line "Recovery emails" says "On: a mailed down is followed by a back-up mail."
    When I turn off recovery emails
    Then the line "Recovery emails" says "Off: downs are mailed; recoveries are not."
    And the API says "shop" has recovery emails off
    When I set the project's downtime delay to "15 minutes"
    Then I see "Saved: downtime delay is 15 minutes (override)."
    And the API says "shop" waits 900 seconds before downtime mail
    And the line "Downtime delay" says "15 minutes (override)."
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A project overrides pause during deploys, then inherits the team again
    Given the team has a project "store" from "acme/store"
    And the team's uptime mail waits 300 seconds, and deploys pause it
    When I open the settings of "store" signed in as "octocat"
    Then the line "Pause during deploys" says "On: deploys pause uptime mail, as the team has it."
    When I set the project's pause during deploys to "off"
    Then I see "Saved: Off: deploys do not pause uptime mail."
    And the API says "store" does not pause alerts during deploys
    And the line "Pause during deploys" says "Off: deploys do not pause uptime mail."
    When I set the project's pause during deploys to "default"
    Then I see "Saved: On: deploys pause uptime mail, as the team has it."
    And the API says "store" inherits pause during deploys
    And the line "Pause during deploys" says "On: deploys pause uptime mail, as the team has it."
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A project that follows the team says what the team has
    Given the team has a project "follows" from "acme/follows"
    And the team's uptime mail waits 90 seconds, and deploys do not pause it
    When I open the settings of "follows" signed in as "octocat"
    Then the line "Downtime delay" says "90 seconds, as the team has it."
    And the line "Pause during deploys" says "Off: deploys do not pause uptime mail, as the team has it."
    When I set the project's downtime delay to "10 minutes"
    Then the line "Downtime delay" says "10 minutes (override)."
    When I set the project's downtime delay to "Team default"
    Then I see "Saved: downtime delay is 90 seconds, as the team has it."
    And the line "Downtime delay" says "90 seconds, as the team has it."

  Scenario: Settings stay as they are when the team's defaults are refused
    Given the team has a project "alone" from "acme/alone"
    And the team's uptime mail defaults are refused
    When I open the settings of "alone" signed in as "octocat"
    Then the line "Downtime delay" says "Team default."
    And the line "Pause during deploys" says "Team default."
    And the line "Uptime alerts" says "On: production down and back up are mailed."
    And the page says nothing of the refusal
