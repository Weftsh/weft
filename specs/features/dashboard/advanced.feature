@browser
Feature: The dashboard: extra settings wait under "Advanced"
  Every extra knob sits behind "Advanced" with a working default, and a new member ships without opening it (the
  PRD's "UI simplicity rules"). A form shows what it cannot do without; what has a default waits under "Advanced",
  closed, saying what it comes to when left alone: a new project's root directory and production branch, a deploy's
  commit, a server's SSH user and port, a bucket's prefix, a cloud account's most servers, how long a token or a share
  link lasts, and an import's Vercel team and Weft project. What is typed there is sent whether it is open or not.

  Background:
    Given octocat is a member of the team

  Scenario: A new project needs only a name and a repository, and deploys with the defaults
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the new project form
    Then the form "New project" asks for "Name" and "GitHub repository", and keeps the rest under "Advanced"
    And its "Advanced" says "the repository's default branch deploys to production, built from its root"
    When I make a project "plain" from "acme/plain"
    Then I am on the project "plain"
    And the API says "plain" lives at the repository's root
    And the API says "plain" deploys "main" to production

  Scenario: A new project's root directory and production branch are set under "Advanced"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I make a project "mono-adv" from "acme/mono" in "apps/web", deploying "release" to production
    Then I am on the project "mono-adv"
    And the API says "mono-adv" lives in "apps/web"
    And the API says "mono-adv" deploys "release" to production

  Scenario: A deploy needs only a branch, and takes a commit under "Advanced"
    Given the team has a project "pinned" from "acme/pinned"
    When I open the project "pinned" signed in as "octocat"
    And I open the deploy form
    Then the form "Deploy" asks for "Branch", and keeps the rest under "Advanced"
    And its "Advanced" says "the branch's latest commit"

  Scenario: Every form with settings under "Advanced" reads well for everyone, on a desktop and on a phone
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the new project form
    And I open its "Advanced"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And the line that opens "Advanced" is big enough for a thumb
