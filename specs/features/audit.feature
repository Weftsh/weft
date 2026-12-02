Feature: Who changed what
  Every change made to the team's projects, servers and accounts is in the activity log, newest first,
  under who made it: the operator's token, or a member by their GitHub login. What was changed is named,
  never a variable's value. Reading changes nothing and is not written down (decision 0029).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A change is written down under who made it
    Given I ran `weft env set shop API_URL https://api.example.com`
    When I run `weft activity`
    Then it prints "the operator's token: env.set /v1/projects/shop/env/API_URL"
    And it prints "the operator's token: projects.create /v1/projects"
    And it does not print "https://api.example.com"

  Scenario: Reading changes nothing, and is not written down
    Given I ran `weft projects list`
    When I run `weft activity`
    Then it does not print "projects.list"

  Scenario: A dry run changes nothing, and is written down as not done
    Given I ran `weft env set shop API_URL https://api.example.com --dry-run`
    When I run `weft activity`
    Then it prints "env.set /v1/projects/shop/env/API_URL (dry run, not done)"
