Feature: Who changed what
  Every change made to the team's projects, servers and accounts is in the activity log, newest first,
  under who made it: the operator's token, or a member by their GitHub login. What was changed is named,
  never a variable's value. Reading changes nothing and is not written down, but for a read that hands out
  a secret: a project's variables' values, or a server's install script. A request the control plane refused
  is written down as refused, with why, once a minute for each caller and operation, and five a minute for a
  caller at most (decisions 0029, 0190).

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

  Scenario: Reading the variables' values is written down, and never a value
    Given I ran `weft env set shop API_URL https://api.example.com`
    And I ran `weft env pull shop --environment production`
    When I run `weft activity`
    Then it prints "the operator's token: env.pull /v1/projects/shop/env/values/production"
    And it does not print "https://api.example.com"

  Scenario: A request refused is written down as refused, with why, once a minute
    Given I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft env set shop API_URL https://api.example.com`
    And the agent runs `weft env set shop API_URL https://api.example.com`
    Then `weft activity` says once "env.set /v1/projects/shop/env/API_URL (refused)"
    When I run `weft activity`
    Then it prints "agent token claude"
    And it prints "reaches the previews of shop only"
    And it does not print "https://api.example.com"
    When 2 minutes pass
    And the agent runs `weft env set shop API_URL https://api.example.com`
    Then `weft activity` says twice "env.set /v1/projects/shop/env/API_URL (refused)"
