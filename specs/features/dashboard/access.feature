@browser
Feature: The dashboard: who may open a project's previews
  A project's previews are open to its team's members until a member says otherwise. From the project's Access
  tab a member lets in a GitHub organisation, team or user, or stops letting them in, as `weft access allow` and
  `weft access deny` do; asks for sign-in on production too; and makes a link that opens a branch's preview for
  someone without GitHub, as `weft share` does (decisions 0019 and 0020). Each is one line that says how it stands,
  with the one thing to do about it beside it.

  Background:
    Given octocat is a member of the team

  Scenario: A new project's previews are open to its team's members, and production is public
    Given the team has a project "gate" from "acme/gate"
    When I open the access of "gate" signed in as "octocat"
    Then I see "Your team's members"
    And I see "Production is public."

  Scenario: A member lets a GitHub organisation in, and the API has it too
    Given the team has a project "gate-org" from "acme/gate"
    When I open the access of "gate-org" signed in as "octocat"
    And I let in "org:acme"
    Then I see "Everyone in the GitHub organisation acme"
    And the API lets "org:acme" into "gate-org"

  Scenario: Stopping someone takes them out of the policy at once
    Given the team has a project "gate-stop" that lets in "user:hubot"
    When I open the access of "gate-stop" signed in as "octocat"
    And I stop letting in "user:hubot"
    Then the page no longer lists "user:hubot"
    And the API does not let "user:hubot" into "gate-stop"

  Scenario: Someone a policy cannot name is refused, in the API's words
    Given the team has a project "gate-bad" from "acme/gate"
    When I open the access of "gate-bad" signed in as "octocat"
    And I let in "everyone"
    Then I see "is not someone a policy can name"
    And the refusal shows "everyone" as code, as the API wrote it between backticks

  Scenario: Asking for sign-in on production is left to a person, and can be undone
    Given the team has a project "gate-prod" from "acme/gate"
    When I open the access of "gate-prod" signed in as "octocat"
    Then the button "Ask for sign-in on production" is marked for a person to confirm
    When I press "Ask for sign-in on production"
    Then I see "Production asks for sign-in too, and lets in the same people."
    And the API says production of "gate-prod" asks for sign-in
    When I press "Make production public"
    Then I see "Production is public."

  Scenario: Share links are off until a member turns them on, a link lasts the days asked, and off stops them all
    Given the team has a project "gate-share" from "acme/gate"
    When I open the access of "gate-share" signed in as "octocat"
    Then I see "Off: nobody without GitHub can open its previews."
    When I press "Turn share links on"
    And I make a share link for "feature/login" lasting "3" days
    Then I see "Anyone with this link can open the preview for 3 days."
    And the link opens the preview of "feature/login" of "gate-share"
    When I press "Turn share links off"
    Then I see "Off: nobody without GitHub can open its previews."
    And the API does not let "share-links" into "gate-share"

  Scenario: The Access tab has nothing axe finds wrong, and nothing scrolls sideways on a phone
    Given the team has a project "gate-look" that lets in "team:acme/design"
    When I open the access of "gate-look" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And opened on a phone, the open tab "Access" is in view
