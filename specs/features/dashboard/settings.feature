@browser
Feature: The dashboard: a project's settings
  A project in a monorepo lives in a folder of its repository (Vercel's Root Directory). From the project's
  Settings tab a member says which folder, as `weft projects update --root-directory` does, and it applies from
  the project's next deploy. What a build runs is not set there: it comes from that folder's vercel.json, or the
  framework Weft finds in it, and the tab says so. The tab also says when the project's apps freeze once nobody
  opens them, and a member changes it for previews and for production apart, as `weft projects update
  --freeze-previews --freeze-production` does, at once (decision 0051).

  Background:
    Given octocat is a member of the team

  Scenario: A member says which folder the project lives in, and the API has it
    Given the team has a project "mono" from "acme/mono"
    When I open the settings of "mono" signed in as "octocat"
    And I set the root directory to "apps/web/"
    Then I see "Saved: mono builds from apps/web from its next deploy."
    And the API says "mono" lives in "apps/web"
    And the page's header says "acme/mono · apps/web"
    And the root directory field holds "apps/web"

  Scenario: Clearing the root directory builds from the repository's root
    Given the team has a project "mono-root" from "acme/mono" in "apps/web"
    When I open the settings of "mono-root" signed in as "octocat"
    Then the root directory field holds "apps/web"
    When I set the root directory to ""
    Then I see "Saved: mono-root builds from the repository's root from its next deploy."
    And the API says "mono-root" lives at the repository's root

  Scenario: A root directory that leaves the repository is refused, and says why
    Given the team has a project "mono-out" from "acme/mono"
    When I open the settings of "mono-out" signed in as "octocat"
    And I set the root directory to "../elsewhere"
    Then I see "the root directory must be a directory inside the repository"
    And the refusal shows "../elsewhere" as code, as the API wrote it between backticks
    And the API says "mono-out" lives at the repository's root

  Scenario: A member keeps previews on, then leaves them to Weft again
    Given the team has a project "idle" from "acme/idle"
    When I open the settings of "idle" signed in as "octocat"
    Then the line "Freezes" says "Previews freeze after 15 idle minutes; production stays on."
    When I choose "Always on" for previews and save
    Then I see "Saved: from now, previews and production stay on."
    And the API says "idle" keeps previews "never" and production "default"
    And the line "Freezes" says "Previews and production stay on."
    When I choose "Weft's default: after 15 idle minutes" for previews and save
    Then the API says "idle" keeps previews "default" and production "default"

  Scenario: Production freezes after the minutes a member chooses, and previews keep theirs
    Given the team has a project "idle-prod" from "acme/idle"
    When I open the settings of "idle-prod" signed in as "octocat"
    And I freeze production after "45" idle minutes and save
    Then I see "Saved: from now, previews freeze after 15 idle minutes; production after 45 idle minutes."
    And the API says "idle-prod" keeps previews "default" and production "45"

  Scenario: Minutes the API cannot take are refused in its words, and nothing changes
    Given the team has a project "idle-out" from "acme/idle"
    When I open the settings of "idle-out" signed in as "octocat"
    And I freeze previews after "20000" idle minutes and save
    Then I see "is not a number of idle minutes from 1 to 10080"
    And the API says "idle-out" keeps previews "default" and production "default"

  Scenario: The settings page reads well for everyone, on a desktop and on a phone
    Given the team has a project "mono-read" from "acme/mono"
    When I open the settings of "mono-read" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And opened on a phone, the open tab "Settings" is in view
    When I open when the project's apps freeze
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
