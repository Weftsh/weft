@browser
Feature: Signing in a program on your own computer
  `weft login` listens on your own computer and opens a page of the control plane's in your browser; you confirm
  there and at GitHub, and the browser takes a one-minute code back to the CLI, which exchanges it for its token (decision 0013). An
  MCP client that may do everything you can does the same by OAuth (decision 0161). Each page's policy lets its one form send the browser on to the
  program on your computer, and nowhere else (decision 0120).

  Background:
    Given octocat is a member of the team

  Scenario: weft login hands the CLI a token
    Given the CLI is waiting on this computer for its sign-in
    When I open the CLI's sign-in page and sign in with GitHub as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    When I press "Sign the CLI in"
    And I choose "octocat" at GitHub, which asks which account I am
    Then the CLI exchanges the code it is handed for a token that works as octocat

  Scenario: An MCP client is let in from the browser, and its token calls tools
    Given an MCP client is waiting on this computer for its sign-in
    When I open the MCP client's sign-in page and sign in with GitHub as "octocat"
    Then the page names the MCP client and octocat
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I press "Allow"
    And I choose "octocat" at GitHub, which asks which account I am
    Then the MCP client exchanges the code it is handed for a token whose "whoami" tool says octocat

  Scenario: The page that asks fits a phone when the program's name is one long word
    Given an MCP client whose name is one word of 64 characters is waiting on this computer for its sign-in
    When I open the MCP client's sign-in page and sign in with GitHub as "octocat"
    Then I see the word of 64 characters
    And nothing scrolls sideways on a phone
