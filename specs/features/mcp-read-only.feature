Feature: An AI product on the web, let in to read
  Claude on the web signs in to a control plane as a program on someone's machine does (decision 0161), but its code goes
  to its own site, and its token is kept there (decision 0241). So the person is told which site asks, whatever it calls
  itself, and is offered reading alone first: projects, deployments, logs and metrics, of every project or of those they
  choose. It can change nothing, and is shown no variable. ChatGPT signs in the same way, and can be let do no more than
  read, whoever lets it in.

  Background:
    Given the control plane is running with GitHub sign-in
    And I ran `weft members add octocat`
    And I ran `weft projects create shop --repo acme/shop`
    And I ran `weft projects create blog --repo acme/blog`

  Scenario: Claude on the web is let in to read, and finds why a build failed
    Given the repository acme/shop builds with "echo 'Error: DATABASE_URL is not set'; exit 1"
    And a server is connected
    And I ran `weft deploy shop`
    And the server takes its next job
    When octocat lets Claude in from claude.ai as the page offers it
    Then the page said "claude.ai" asks, and offered reading alone first
    And Claude lists the projects "blog, shop"
    And Claude reads "DATABASE_URL is not set" in the log of the latest deployment of "shop"

  Scenario: It is offered only what it may use, and refused the rest
    When octocat lets Claude in from claude.ai as the page offers it
    Then Claude is offered tools that read and none that change anything
    And Claude is refused every tool it was not offered
    And Claude is refused the API's own routes for them

  Scenario: Someone lets it read one project and no other
    When octocat lets Claude in from claude.ai to read "shop" alone
    Then Claude lists the projects "shop"
    And Claude is refused the logs of "blog"
    Given I ran `weft projects delete shop`
    And I ran `weft projects create shop --repo acme/another`
    Then Claude is refused the logs of "shop"
    And Claude lists the projects ""

  Scenario: The team sees what each client may do, and ends it
    When octocat lets Claude in from claude.ai to read "shop" alone
    And I run `weft tokens list`
    Then it prints "shop, to read alone"
    When I run `weft activity`
    Then it prints "at claude.ai read"
    When I revoke Claude's token
    Then the MCP client is told to sign in again

  Scenario: Someone who wants it to deploy says so
    When octocat lets Claude in from claude.ai to do everything they can
    And the MCP client calls its "create_project" tool for "docs" from "acme/docs"
    Then `weft projects list` shows "docs"

  Scenario: ChatGPT is let in to read, and is refused the rest
    When octocat lets ChatGPT in from chatgpt.com as the page offers it
    Then the page said "chatgpt.com" asks, and offered reading alone first
    And ChatGPT lists the projects "blog, shop"
    And ChatGPT is offered tools that read and none that change anything
    And ChatGPT is refused every tool it was not offered
    And ChatGPT is refused the API's own routes for them

  Scenario: Nobody can let ChatGPT do more than read
    When octocat's browser answers ChatGPT that it may do everything, which the page does not offer
    Then the browser is asked again, told "It can only be let in to read", and ChatGPT was sent nothing

  Scenario Outline: A code goes to the very address each site is known by, and to nothing like it
    When an MCP client registers to be sent its code at "<address>"
    Then the registration is refused as "invalid_redirect_uri"

    Examples:
      | address                                                            |
      | https://claude.ai.evil.example/api/mcp/auth_callback               |
      | http://claude.ai/api/mcp/auth_callback                             |
      | https://claude.ai:8443/api/mcp/auth_callback                       |
      | https://claude.ai/api/mcp/auth_callback/elsewhere                  |
      | https://claude.ai/api/mcp/auth_callback?next=elsewhere             |
      | https://claude.ai@evil.example/api/mcp/auth_callback               |
      | https://chatgpt.com/connector/oauth/abc                            |
      | http://chatgpt.com/connector_platform_oauth_redirect               |
      | https://chatgpt.com/connector_platform_oauth_redirect/             |
      | https://chatgpt.com.evil.example/connector_platform_oauth_redirect |
      | https://chat.openai.com/connector_platform_oauth_redirect          |
