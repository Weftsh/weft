Feature: MCP from the control plane, signed in in the browser
  An MCP client connects to the control plane by its address, `/v1/mcp`, with no `weft` binary (decisions 0161 and
  0213). `/v1/mcp` requires OAuth or a bearer (401 on connect for OAuth 2.1 discovery). Keyless calculators live at
  `/v1/mcp/keyless` without a token. The first time a client needs to act as a person, it opens their browser: they
  sign in with GitHub, allow it on the control plane's own page, and their browser hands the client a code on their
  own machine, which the client exchanges for a token of its own. To let it do everything they can, GitHub confirms that
  it is they, also in a browser that is signed in already (decision 0013). A client given a token by hand sends it as a bearer.

  Background:
    Given the control plane is running with GitHub sign-in
    And I ran `weft members add octocat`

  Scenario: A member lets an MCP client in from the browser, and it calls tools as them
    When an MCP client connects with no token
    Then it is told where to sign in
    When octocat lets the MCP client in from the browser
    And the MCP client exchanges its code
    Then the MCP client is handed a token that works for 90 days
    And the MCP client's "whoami" tool says "octocat"
    When the MCP client calls its "create_project" tool for "shop" from "acme/shop"
    Then `weft projects list` shows "shop"

  Scenario: A client may do everything once GitHub confirms who allows it
    Given octocat is signed in to a browser
    When the MCP client is let do everything from that browser and GitHub says it is octocat
    Then the browser went to GitHub, which had them choose their account
    When the MCP client exchanges its code
    Then the MCP client is handed a token that works for 90 days
    When the MCP client calls its "create_project" tool for "shop" from "acme/shop"
    Then `weft projects list` shows "shop"

  Scenario: Somebody else at a browser left signed in lets no client do everything
    Given octocat is signed in to a browser
    When the MCP client is let do everything from that browser and GitHub says it is monalisa
    Then the browser says "octocat asked, and GitHub says that you are monalisa", and the MCP client was sent nothing
    And octocat is still signed in to that browser

  Scenario: Keyless tools answer without a token
    When an MCP client lists keyless tools with no token
    Then only keyless MCP tools are listed
    When an MCP client calls the keyless "vercel_savings" tool
    Then the keyless tool answers without an error

  Scenario: Every tool has a title a person can read
    When an MCP client lists keyless tools with no token
    Then every tool it lists has a title of its own
    When octocat lets the MCP client in from the browser
    And the MCP client exchanges its code
    And the MCP client lists its tools
    Then every tool it lists has a title of its own

  Scenario: A code is exchanged once, only with its own verifier, and within a minute
    When octocat lets the MCP client in from the browser
    And the MCP client exchanges its code with another verifier
    Then the exchange is refused as "invalid_grant"
    When the MCP client exchanges its code
    Then the MCP client is handed a token that works for 90 days
    When the MCP client exchanges its code
    Then the exchange is refused as "invalid_grant"
    When octocat lets the MCP client in from the browser
    And two minutes pass
    And the MCP client exchanges its code
    Then the exchange is refused as "invalid_grant"

  Scenario: A code goes only to a program on the person's own machine
    When an MCP client registers to be sent its code at "https://evil.example/callback"
    Then the registration is refused as "invalid_redirect_uri"
    When an MCP client asks octocat's browser to send its code to "http://evil.example:50123/callback"
    Then the browser shows "This sign-in cannot go on" and goes nowhere else

  Scenario: Someone who says no, or is not a member, lets no client in
    When octocat says no to the MCP client in the browser
    Then the MCP client is told "access_denied" and has no code
    When monalisa lets the MCP client in from the browser
    Then the MCP client is told "access_denied" and has no code

  Scenario: A token works for MCP only while its member is on the team
    When octocat lets the MCP client in from the browser
    And the MCP client exchanges its code
    Then the MCP client's "whoami" tool says "octocat"
    When I run `weft members remove octocat`
    Then the MCP client is told to sign in again

  Scenario: A client of MCP's newest revision and one of before use the same address
    When octocat lets the MCP client in from the browser
    And the MCP client exchanges its code
    And the MCP client of the newest revision asks what is offered
    Then it is told of "2026-07-28" and "2025-11-25"
    And it reads the page "ui://weft/deploy-status.html" and the skill "skill://deploy-to-weft/SKILL.md"
    And the MCP client's "whoami" tool says "octocat"

  Scenario: The person is asked before their agent deletes a project
    When octocat lets the MCP client in from the browser
    And the MCP client exchanges its code
    And the MCP client calls its "create_project" tool for "shop" from "acme/shop"
    And the MCP client of the newest revision asks to delete "shop"
    Then its person is asked, and told it is "shop"
    When the person says no
    Then `weft projects list` shows "shop"
    When the MCP client of the newest revision asks to delete "shop"
    And the person says yes
    Then `weft projects list` does not show "shop"
