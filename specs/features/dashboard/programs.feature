@browser
Feature: Signing in a program on your own computer
  `weft login` listens on your own computer and opens a page of the control plane's in your browser; you confirm
  there, and the browser takes a token back to the CLI (decision 0013). The page's policy lets its one form send the
  browser on to the program on your computer, and nowhere else (decision 0120).

  Background:
    Given octocat is a member of the team

  Scenario: weft login hands the CLI a token
    Given the CLI is waiting on this computer for its sign-in
    When I open the CLI's sign-in page and sign in with GitHub as "octocat"
    And I press "Sign the CLI in"
    Then the CLI is handed a token that works as octocat
