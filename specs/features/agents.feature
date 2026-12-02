Feature: Coding agents
  Agents get every operation people get: the same contract, served as MCP tools by `weft mcp`.

  Background:
    Given the control plane is running

  Scenario: An agent finds the tools, creates a project and deploys it through MCP
    When an agent sends these messages to `weft mcp`
      """
      {"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}
      {"jsonrpc":"2.0","method":"notifications/initialized"}
      {"jsonrpc":"2.0","id":2,"method":"tools/list"}
      {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"create_project","arguments":{"name":"shop","repo":"acme/shop"}}}
      {"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"deploy","arguments":{"name":"shop","branch":"feature/x"}}}
      """
    Then every answer succeeded
    And the tools listed are every operation in the contract
    And `weft deployments list shop` lists "feature/x"

  Scenario: An agent is told what went wrong in words it can act on
    When an agent sends these messages to `weft mcp`
      """
      {"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_project","arguments":{"name":"nope"}}}
      """
    Then the answer is a tool error saying "no project called nope (not_found)"
