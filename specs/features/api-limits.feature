Feature: The API holds each caller to a rate
  One caller sending too much cannot slow the control plane down for everyone else (decision 0184). The API takes at
  most so many requests from each person, agent token and app, from each team's people and agent tokens together, and
  from each server's agent, and tells whoever sends more how long to wait. What it refuses is not done. The operator's
  own token is never held back. Every control plane holds callers to a rate; its operator says how much, or turns it
  off.

  Scenario: An agent that sends too much is told how long to wait, and what it asked for is not done
    Given the control plane takes 3 requests a minute from each person and agent token
    And I ran `weft projects create shop --repo acme/shop`
    And I made an agent token "claude" with `weft tokens create --name claude --project shop`
    And the agent ran `weft deployments list shop`
    And the agent ran `weft deployments list shop`
    And the agent ran `weft deployments list shop`
    When the agent runs `weft deploy shop --branch fix/login`
    Then the command fails with exit code 9
    And it says "too many requests from agent token claude"
    And it says "the API takes 3 a minute from each person and agent token (decision 0184): try again in 20 seconds"
    And shop has 0 deployments
    When 20 seconds pass
    And the agent runs `weft deploy shop --branch fix/login`
    Then the command succeeds

  Scenario: Another agent token and the operator are answered while one agent token is held back
    Given the control plane takes 3 requests a minute from each person and agent token
    And I ran `weft projects create shop --repo acme/shop`
    And I made an agent token "claude" with `weft tokens create --name claude --project shop`
    And the agent ran `weft deployments list shop`
    And the agent ran `weft deployments list shop`
    And the agent ran `weft deployments list shop`
    And the agent is held back from `weft deployments list shop`
    And I made an agent token "codex" with `weft tokens create --name codex --project shop`
    When the agent runs `weft deployments list shop`
    Then the command succeeds
    And I can run `weft deployments list shop`
    And I can run `weft deployments list shop`
    And I can run `weft deployments list shop`
    And I can run `weft deployments list shop`

  Scenario: A team's people and agent tokens share the team's rate
    Given the control plane takes 2 requests a minute from each team's people and agent tokens together
    And I ran `weft projects create shop --repo acme/shop`
    And I made an agent token "claude" with `weft tokens create --name claude --project shop`
    And the agent ran `weft deployments list shop`
    And the agent ran `weft deployments list shop`
    And I made an agent token "codex" with `weft tokens create --name codex --project shop`
    When the agent runs `weft deployments list shop`
    Then the command fails with exit code 9
    And it says "too many requests from team_default's people and agent tokens together"
    And I can run `weft deployments list shop`
