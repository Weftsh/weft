Feature: Tokens for agents
  A member makes a token for a coding agent that reaches one project, its previews only unless they say
  production too, and stops on a day they choose. The token is shown once; the agent can deploy and read
  within its reach and nothing beyond it, and the activity log says which agent token did what, and whose it
  is. Revoking it stops it on its next request (decision 0030).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And I ran `weft projects create blog --repo acme/blog`

  Scenario: An agent token scoped to previews cannot touch production
    Given I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft deploy shop --branch fix/login`
    Then the command succeeds
    When the agent runs `weft deploy shop`
    Then the command fails with exit code 4
    And it says "reaches the previews of shop only"
    When the agent runs `weft env set shop API_URL https://api.example.com`
    Then the command fails with exit code 4
    When the agent runs `weft env set shop API_URL https://staging.example.com --environment preview`
    Then the command succeeds
    When the agent runs `weft rollback shop`
    Then the command fails with exit code 4
    And shop has 1 deployment

  Scenario: An agent token reads its project and nothing else
    Given I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft deployments list shop`
    Then the command succeeds
    When the agent runs `weft deploy blog --branch fix/login`
    Then the command fails with exit code 4
    And it says "reaches shop only"
    When the agent runs `weft env list blog`
    Then the command fails with exit code 4

  Scenario: A production token deploys production, and no agent token manages the team
    Given I made an agent token "release" with `weft tokens create --name release --project shop --reach production`
    When the agent runs `weft deploy shop`
    Then the command succeeds
    When the agent runs `weft tokens create --name another --project shop`
    Then the command fails with exit code 4
    And it says "a person's token"
    When the agent runs `weft members add mallory`
    Then the command fails with exit code 4
    When the agent runs `weft servers connect 203.0.113.7`
    Then the command fails with exit code 4

  Scenario: The token is shown once, listed without it, and stops when revoked
    Given I made an agent token "claude" with `weft tokens create --name claude --project shop --days 7`
    When I run `weft tokens list`
    Then it prints "claude"
    And it prints "previews of shop"
    And it does not print the agent's token
    When I revoke the agent's token
    And the agent runs `weft deployments list shop`
    Then the command fails with exit code 4

  Scenario: A token stops working on the day it runs out
    Given I made an agent token "claude" with `weft tokens create --name claude --project shop --days 1`
    When 2 days pass
    And the agent runs `weft deployments list shop`
    Then the command fails with exit code 4

  Scenario: The activity log says which agent token made a change, and whose it is
    Given I made an agent token "claude" with `weft tokens create --name claude --project shop`
    And the agent ran `weft deploy shop --branch fix/login`
    When I run `weft activity`
    Then it prints "agent token claude (tok_3) of the operator: deployments.create /v1/projects/shop/deployments"
