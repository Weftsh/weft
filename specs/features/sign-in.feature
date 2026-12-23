Feature: Signing in with GitHub
  People sign in with GitHub (decision 0013). Anyone can prove who they are; only the team's members can use
  the API. `weft login` signs a member in through the browser, where GitHub confirms who they are, and keeps a token of
  their own, which works for 90 days and stops sooner when they are no longer a member (decision 0066).

  Background:
    Given the control plane is running with GitHub sign-in

  Scenario: A member logs in from the CLI and acts as themselves
    Given I ran `weft members add Octocat`
    When octocat runs `weft login` and signs in with GitHub in the browser
    Then `weft login` says "Signed in as octocat"
    And `weft whoami` with their saved token says "octocat"
    And `weft projects list` with their saved token succeeds

  Scenario: In a browser that is signed in already, the CLI gets its code once GitHub confirms who pressed the button
    Given I ran `weft members add octocat`
    And octocat is signed in to a browser
    When `weft login` is confirmed in that browser and GitHub says it is octocat
    Then the browser went to GitHub, which had them choose their account
    And `weft login` says "Signed in as octocat"
    And `weft whoami` with their saved token says "octocat"

  Scenario: Somebody else at GitHub gets nothing from a browser that was left signed in
    Given I ran `weft members add octocat`
    And I ran `weft members add monalisa`
    And octocat is signed in to a browser
    When `weft login` is confirmed in that browser and GitHub says it is monalisa
    Then the browser is told "octocat asked, and GitHub says that you are monalisa"
    And `weft login` is still waiting, with no token
    And octocat is still signed in to that browser

  Scenario: A token from `weft login` works for 90 days, then `weft login` makes a new one
    Given I ran `weft members add octocat`
    When octocat runs `weft login` and signs in with GitHub in the browser
    Then `weft login` says "it works for 90 days"
    When 89 days pass
    Then `weft projects list` with their saved token succeeds
    When 2 days pass
    Then `weft projects list` with their saved token fails with exit code 4
    When octocat runs `weft login` and signs in with GitHub in the browser
    Then `weft projects list` with their saved token succeeds

  Scenario: Someone who is not a member can sign in, but gets no token
    When monalisa runs `weft login` and signs in with GitHub in the browser
    Then the browser is told "not a member of this team"
    And `weft login` fails, saying "monalisa is not a member"

  Scenario: A member of another team never sees this team's projects, and may reuse the name on a host of its own
    Given I ran `weft projects create shop --repo acme/shop`
    And octocat is a member of another team
    And octocat ran `weft login` and signed in with GitHub in the browser
    Then `weft projects list` with their saved token does not say "shop"
    And `weft projects get shop` with their saved token fails with exit code 5
    And `weft projects create shop --repo other/shop` with their saved token succeeds
    And their "shop" and this team's "shop" have different free hosts

  Scenario: A member of another team never sees this team's servers, nor labels or diagnoses them
    Given I ran `weft servers connect 203.0.113.7`
    And another server, srv_big, with 8192 MB calls in
    And octocat is a member of another team
    And octocat ran `weft login` and signed in with GitHub in the browser
    Then `weft servers list` with their saved token does not say "203.0.113.7"
    And `weft servers list` with their saved token does not say "srv_big"
    And `weft servers label srv_big preview` with their saved token fails with exit code 5
    And `weft servers diagnose srv_big` with their saved token fails with exit code 5
    When I run `weft servers list`
    Then it prints "srv_big"
    And it prints "203.0.113.7"

  Scenario: A member of another team never sees this team's cloud accounts, nor its activity
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And octocat is a member of another team
    And octocat ran `weft login` and signed in with GitHub in the browser
    Then `weft clouds list` with their saved token does not say "fsn1"
    And `weft activity` with their saved token does not say "clouds.connect"
    And `weft servers create hetzner` with their saved token fails with exit code 5
    When I run `weft activity`
    Then it prints "clouds.connect"

  Scenario: Removing a member stops their token on the next request
    Given I ran `weft members add octocat`
    And octocat ran `weft login` and signed in with GitHub in the browser
    When I run `weft members remove octocat`
    Then `weft projects list` with their saved token fails with exit code 4

  Scenario: Members are listed, and a login that cannot exist is refused
    Given I ran `weft members add octocat`
    When I run `weft members list`
    Then it prints "octocat"
    When I run `weft members add "not a login"`
    Then the command fails with exit code 3

  Scenario: A sign-in started in one browser cannot be finished in another
    When a sign-in is started in one browser and GitHub sends octocat back to another
    Then the other browser is refused with "start signing in again"

  Scenario: Signing in only ever leads back to this control plane
    When a browser starts signing in with next "https://evil.example/steal"
    And octocat signs in with GitHub in that browser
    Then the browser ends up on this control plane's own page
