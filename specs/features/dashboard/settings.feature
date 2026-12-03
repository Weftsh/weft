@browser
Feature: The dashboard: a project's settings
  A project in a monorepo lives in a folder of its repository (Vercel's Root Directory). From the project's
  Settings tab a member says which folder, as `weft projects update --root-directory` does, and it applies from
  the project's next deploy. What a build runs is not set there: it comes from that folder's vercel.json, or the
  framework Weft finds in it, and the tab says so.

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

  Scenario: The settings page reads well for everyone, on a desktop and on a phone
    Given the team has a project "mono-read" from "acme/mono"
    When I open the settings of "mono-read" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And opened on a phone, the open tab "Settings" is in view
