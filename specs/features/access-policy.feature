Feature: Who may open a project
  Each project says who may open its previews: its team's members by default, and the GitHub organisations,
  teams and users it names; it can ask for sign-in on production too (decision 0019). The router checks the
  policy on every request, so a change reaches the next request once the server has refreshed its routes. What
  GitHub says of someone's organisations and teams counts for an hour; then their browser goes through GitHub
  again, without asking them anything, so someone removed from an organisation is kept out within the hour
  (decision 0072).

  Background:
    Given the control plane is running with GitHub sign-in
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>The login preview</h1>' > dist/index.html" into "dist"
    And a server is connected
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job

  Scenario: A GitHub organisation is let into a project's previews
    Given I ran `weft access allow shop org:acme`
    And the server refreshes its routes
    When monalisa of the GitHub org acme opens "feature-login--shop.preview.test/" and signs in with GitHub
    Then the browser shows "<h1>The login preview</h1>"

  Scenario: Someone outside the organisation is still kept out
    Given I ran `weft access allow shop org:acme`
    And the server refreshes its routes
    When hubot of the GitHub org globex opens "feature-login--shop.preview.test/" and signs in with GitHub
    Then the browser was never shown "The login preview"

  Scenario: Someone removed from the organisation is kept out within the hour
    Given I ran `weft access allow shop org:acme`
    And the server refreshes its routes
    And monalisa of the GitHub org acme opened "feature-login--shop.preview.test/" and signed in with GitHub
    When monalisa leaves the GitHub org acme
    And 59 minutes pass
    And monalisa opens "feature-login--shop.preview.test/" again, still signed in to GitHub
    Then the browser shows "<h1>The login preview</h1>"
    And the browser did not go through GitHub
    When 2 minutes pass
    And monalisa opens "feature-login--shop.preview.test/" again, still signed in to GitHub
    Then the browser went through GitHub on the way
    And the browser was never shown "The login preview"
    And the browser is told "monalisa is not allowed to open this preview"

  Scenario: Past the hour, someone still in the organisation goes through GitHub again and carries on
    Given I ran `weft access allow shop org:acme`
    And the server refreshes its routes
    And monalisa of the GitHub org acme opened "feature-login--shop.preview.test/" and signed in with GitHub
    When 61 minutes pass
    And monalisa opens "feature-login--shop.preview.test/" again, still signed in to GitHub
    Then the browser went through GitHub on the way
    And the browser shows "<h1>The login preview</h1>"

  Scenario: A named GitHub user is let in, and kept out again
    Given I ran `weft access allow shop user:hubot`
    And the server refreshes its routes
    And hubot opened "feature-login--shop.preview.test/" and signed in with GitHub
    When I run `weft access deny shop user:hubot`
    And the server refreshes its routes
    And hubot opens "feature-login--shop.preview.test/" again
    Then the browser was never shown "The login preview"

  Scenario: The policy is shown as people name it
    Given I ran `weft access allow shop team:acme/design`
    When I run `weft access show shop`
    Then it prints "team-members"
    And it prints "team:acme/design"
    And it prints "Production is public."

  Scenario: Protecting production asks for sign-in there too
    Given I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft members add octocat`
    And I ran `weft access protect-production shop on`
    And the server refreshes its routes
    When a program asks for "shop.weft.test/" with no session
    Then it gets 401, saying "sign in with GitHub" and "x-weft-protection-bypass"
    When octocat opens "shop.weft.test/" and signs in with GitHub
    Then the browser shows "<h1>The login preview</h1>"

  Scenario: A policy names two hundred at most
    Given shop's access policy names 199
    And I ran `weft access allow shop user:hubot`
    When I run `weft access allow shop user:monalisa`
    Then the command fails with exit code 6
    And it says "this project's access policy names 200 already, the most it may: take one off with `weft access deny`, or let in a GitHub organisation or team, which counts as one"
    When I run `weft access deny shop user:hubot`
    And I run `weft access allow shop user:monalisa`
    Then the command succeeds
    When I run `weft access show shop`
    Then it prints "user:monalisa"

  Scenario: Someone a policy cannot name is refused with what to write
    When I run `weft access allow shop group:acme`
    Then the command fails with exit code 3
    And it says "team-members, org:<org>, team:<org>/<team>, user:<login> or share-links"
