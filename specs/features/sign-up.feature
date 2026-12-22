Feature: Signing up with GitHub
  On a control plane open to sign-up (the hosted one, decision 0041), anyone who signs in with GitHub and is on
  no team gets a team of their own, named for their login, as its first member: they connect their own servers,
  make their own projects, and see nobody else's. A control plane that is not open to sign-up (self-host's
  default) lets in only the people a member adds (sign-in.feature).

  Background:
    Given the control plane is running with GitHub sign-in, open to sign-up
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: Someone new signs in and gets a team of their own
    When monalisa runs `weft login` and signs in with GitHub in the browser
    Then `weft login` says "Signed in as monalisa"
    And `weft members list` with their saved token says "monalisa"
    And `weft projects list` with their saved token does not say "shop"
    And `weft projects create blog --repo monalisa/blog` with their saved token succeeds
    When I run `weft projects list`
    Then it does not print "blog"

  Scenario: Signing in twice at once makes one team
    When monalisa signs in with GitHub in two browsers at once
    Then monalisa is on 1 team

  Scenario: Someone whose GitHub login is "default" gets a team of their own, never the first team
    When default runs `weft login` and signs in with GitHub in the browser
    Then `weft projects list` with their saved token does not say "shop"
    And `weft members list` with their saved token says "default"

  Scenario: A member of a team signs in to that team, and no team is made for them
    Given I ran `weft members add octocat`
    When octocat runs `weft login` and signs in with GitHub in the browser
    Then `weft projects list` with their saved token says "shop"
    And octocat is on 1 team

  Scenario: Someone removed from their last team gets a team of their own, without what they were removed from
    Given I ran `weft members add octocat`
    And octocat ran `weft login` and signed in with GitHub in the browser
    When I run `weft members remove octocat`
    Then `weft projects list` with their saved token fails with exit code 4
    When octocat runs `weft login` and signs in with GitHub in the browser
    Then `weft projects list` with their saved token does not say "shop"
    And `weft members list` with their saved token says "octocat"

  # Anyone here may add anyone, so whoever is added says yes to it first: their browser is shown who asked and who is on
  # the team, and `weft login` goes on once they have joined.
  Scenario: Someone a member adds is on the team once they have said yes to it
    Given monalisa ran `weft login` and signed in with GitHub in the browser
    And `weft members add octocat` with their saved token succeeds
    Then `weft members list` with their saved token says "octocat (asked by monalisa, not on the team yet)"
    And octocat is on 0 teams
    When octocat runs `weft login` and signs in with GitHub in the browser
    Then `weft members list` with their saved token says "monalisa"
    And `weft members list` with their saved token does not say "not on the team yet"
    And octocat is on 1 team

  Scenario: Someone asked onto a team says yes on the way to its preview, and is in it
    Given the repository acme/shop builds with "mkdir -p dist && echo '<h1>The login preview</h1>' > dist/index.html" into "dist"
    And a server is connected
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And I ran `weft members add monalisa`
    And monalisa ran `weft login` and signed in with GitHub in the browser
    And `weft members add octocat` with their saved token succeeds
    When octocat opens "feature-login--shop.preview.test/" and signs in with GitHub
    Then octocat is on 1 team
    When the server refreshes its routes
    And octocat opens "feature-login--shop.preview.test/" again
    Then the browser shows "<h1>The login preview</h1>"

  Scenario: Whoever starts a team and is removed from it by a member does not get it back
    Given monalisa ran `weft login` and signed in with GitHub in the browser
    And `weft members add octocat` with their saved token succeeds
    And octocat ran `weft login` and signed in with GitHub in the browser
    And `weft members remove monalisa` with their saved token succeeds
    When monalisa runs `weft login` and signs in with GitHub in the browser
    Then `weft members list` with their saved token says "monalisa"
    And `weft members list` with their saved token does not say "octocat"
