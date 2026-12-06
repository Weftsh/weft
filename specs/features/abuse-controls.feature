Feature: Hosted abuse controls: a GitHub account old enough, and how much a team adds in a day
  A hosted control plane holds back what free subdomains attract (decision 0088). A team of one's own is for a
  GitHub account old enough, though a team may add anyone as a member. Each team adds only so many projects and
  servers in any 24 hours, and what it added counts for those 24 hours whether or not it is still there. Every
  refusal says how long to wait. A self-hosted control plane sets none of this.

  Scenario: A GitHub account too new for a team of its own is told how long to wait
    Given the control plane is open to sign-up for GitHub accounts at least 30 days old
    And monalisa's GitHub account was made 3 days ago
    When monalisa runs `weft login` and signs in with GitHub in the browser
    Then `weft login` fails, saying "monalisa's GitHub account is 3 days old: a team of your own here needs one at least 30 days old, in 27 days. A member of a team can add you now with `weft members add monalisa`."
    And monalisa is on 0 teams

  Scenario: The dashboard tells a GitHub account too new for a team of its own how long to wait
    Given the control plane is open to sign-up for GitHub accounts at least 30 days old
    And monalisa's GitHub account was made 29 days ago
    When monalisa signs in with GitHub in a browser
    Then the dashboard's sign-in check is refused with 403, saying "monalisa's GitHub account is 29 days old: a team of your own here needs one at least 30 days old, in 1 day. A member of a team can add you now with `weft members add monalisa`."

  Scenario: An account old enough gets a team of its own
    Given the control plane is open to sign-up for GitHub accounts at least 30 days old
    And monalisa's GitHub account was made 30 days ago
    When monalisa runs `weft login` and signs in with GitHub in the browser
    Then `weft login` says "Signed in as monalisa"
    And monalisa is on 1 team

  Scenario: A team may add a new account as a member
    Given the control plane is open to sign-up for GitHub accounts at least 30 days old
    And monalisa's GitHub account was made 3 days ago
    And I ran `weft members add monalisa`
    When monalisa runs `weft login` and signs in with GitHub in the browser
    Then `weft login` says "Signed in as monalisa"
    And monalisa is on 1 team

  Scenario: A team adds as many projects in a day as the control plane allows, and the next waits a day
    Given the control plane allows 2 projects a day for each team
    And I ran `weft projects create shop --repo acme/shop`
    And I ran `weft projects create blog --repo acme/blog`
    When I run `weft projects create docs --repo acme/docs`
    Then the command fails with exit code 9
    And it says "This team has added 2 projects in the last 24 hours, as many as this control plane allows in a day: the next can be added in 24 hours."
    When 23 hours pass
    And I run `weft projects create docs --repo acme/docs`
    Then it says "the next can be added in 1 hour"
    When 1 hour passes
    Then I can run `weft projects create docs --repo acme/docs`

  Scenario: A project refused for another reason leaves the allowance as it was
    Given the control plane allows 1 project a day for each team
    When I run `weft projects create shop --repo not-a-repository`
    Then the command fails with exit code 3
    And I can run `weft projects create shop --repo acme/shop`

  Scenario: Each team has an allowance of its own
    Given the control plane is open to sign-up for GitHub accounts at least 30 days old
    And the control plane allows 1 project a day for each team
    And monalisa's GitHub account was made 400 days ago
    And I ran `weft projects create shop --repo acme/shop`
    And monalisa ran `weft login` and signed in with GitHub in the browser
    Then `weft projects create blog --repo monalisa/blog` with their saved token succeeds

  Scenario: A server removed still counts toward the day's servers
    Given the control plane allows 1 server a day for each team
    And I ran `weft servers connect 203.0.113.10`
    And I removed the server it connected
    When I run `weft servers connect 203.0.113.11`
    Then the command fails with exit code 9
    And it says "This team has added 1 server in the last 24 hours, as many as this control plane allows in a day: the next can be added in 24 hours."

  Scenario: A self-hosted control plane allows any number
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And I ran `weft projects create blog --repo acme/blog`
    And I ran `weft projects create docs --repo acme/docs`
    When I run `weft servers connect 203.0.113.10`
    Then the command succeeds
