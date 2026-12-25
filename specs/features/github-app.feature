Feature: Private repositories through Weft's GitHub App
  A team installs Weft's GitHub App on the repositories it chooses, from the dashboard or GitHub. Weft then clones
  them, private or public, with a token GitHub gives for one repository at a time, read-only, for an hour, from
  that team's own installation; and a push the App delivers deploys only that team's projects (decision 0045).
The same installation comments each pull request's preview link, with a token that writes that repository's pull
requests alone, so a team's pull requests get the comment with no token of the operator's (decision 0092).
  Someone can link an installation only if it is their own account's, or an organisation's they are an admin of,
  and an installation belongs to one team. A project made from a repository the team's installation covers deploys
  the repository's default branch to production unless it names another (decision 0065).

  Background:
    Given the control plane is running with Weft's GitHub App
    And the App is installed on the GitHub account "acme" with the repositories "acme/shop" and "acme/secret"

  Scenario: An admin of the organisation links the App to their team, and its repositories are listed
    Given octocat is an admin of the GitHub organisation "acme"
    When octocat finishes installing the App on "acme" in the browser
    Then the browser lands on the dashboard
    And `weft github repos` lists "acme/shop" and "acme/secret"
    And octocat's team's activity log says once that octocat "connected installation"

  Scenario: A member of the organisation who is not an admin cannot link it
    Given hubot is a member of the GitHub organisation "acme", not an admin
    When hubot finishes installing the App on "acme" in the browser
    Then the page says "Only an admin of acme can connect its installation"
    And the page says "Carry on to Weft"
    And hubot's team has no repositories from the App

  Scenario: An installation another team linked stays with that team
    Given octocat is an admin of the GitHub organisation "acme"
    And octocat linked the App on "acme" to their team
    And monalisa is an admin of the GitHub organisation "acme"
    When monalisa finishes installing the App on "acme" in the browser
    Then the page says "already connected to another team"
    And monalisa's team has no repositories from the App

  Scenario: A server building a private repository gets a token for that repository alone
    Given octocat is an admin of the GitHub organisation "acme"
    And octocat linked the App on "acme" to their team
    And octocat's team has a project "secret" from "acme/secret" and a connected server
    When the server claims the build of "secret"
    Then the build carries a token GitHub gave for "acme/secret" alone, to read its contents

  Scenario: A build gets its token from the App installed again when Weft was not told that it was uninstalled
    Given octocat is an admin of the GitHub organisation "acme"
    And octocat linked the App on "acme" to their team
    And the App is uninstalled from "acme" on GitHub and Weft is not told
    And the App is installed on the GitHub account "acme" with the repositories "acme/shop" and "acme/secret"
    And octocat linked the App on "acme" to their team
    And octocat's team has a project "secret" from "acme/secret" and a connected server
    When the server claims the build of "secret"
    Then the build carries a token GitHub gave for "acme/secret" alone, to read its contents

  Scenario: Another team's project from the same repository gets no token
    Given octocat is an admin of the GitHub organisation "acme"
    And octocat linked the App on "acme" to their team
    And monalisa's team has a project "copy" from "acme/secret" and a connected server
    When the server claims the build of "copy"
    Then the build carries no token

  Scenario: The team's installation comments on its pull requests, with a token for that repository alone
    Given octocat is an admin of the GitHub organisation "acme"
    And octocat linked the App on "acme" to their team
    And octocat's team has a project "shop" from "acme/shop"
    And pull request #7 from "feature/login" is open on acme/shop
    When the App delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then pull request #7 has one comment from Weft saying "https://feature-login--shop.preview.test"
    And that comment was written with a token GitHub gave for "acme/shop" alone, to write its pull requests

  Scenario: A push the App delivers deploys only the projects of the team that installed it
    Given octocat is an admin of the GitHub organisation "acme"
    And octocat linked the App on "acme" to their team
    And octocat's team has a project "shop" from "acme/shop"
    And monalisa's team has a project "copy" from "acme/shop"
    When the App delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then shop has 1 deployment
    And copy has 0 deployments

  Scenario: A project from a repository the App covers deploys its default branch to production
    Given octocat is an admin of the GitHub organisation "acme"
    And octocat linked the App on "acme" to their team
    And the default branch of "acme/secret" on GitHub is "trunk"
    When octocat runs `weft projects create secret --repo acme/secret`
    Then it prints "branch  trunk"
    When octocat runs `weft projects create billing --repo acme/secret --production-branch release`
    Then it prints "branch  release"
    When monalisa runs `weft projects create copy --repo acme/secret`
    Then it prints "branch  main"

  Scenario: Uninstalling the App on GitHub unlinks it
    Given octocat is an admin of the GitHub organisation "acme"
    And octocat linked the App on "acme" to their team
    When the App delivers that it was uninstalled from "acme"
    Then octocat's team has no repositories from the App

  Scenario: The log says that the App is sent every event Weft acts on
    Given the App is subscribed to the events "push, pull_request"
    When the control plane checks which events the App is sent
    Then the line for its log is "the GitHub App is sent every event Weft acts on: push, pull_request"

  Scenario Outline: The log names each event the App is not sent, and says where to turn it on
    Given the App is subscribed to the events "<subscribed>"
    When the control plane checks which events the App is sent
    Then the line for its log is "the GitHub App is not sent <missing>, which Weft acts on: turn <it> on under 'Permissions & events' in the App's settings on GitHub"

    Examples:
      | subscribed   | missing               | it   |
      | push, issues | pull_request          | it   |
      | pull_request | push                  | it   |
      | issues       | push and pull_request | both |

  Scenario Outline: The log says when the App's events could not be checked, and the App works on
    Given octocat is an admin of the GitHub organisation "acme"
    And octocat linked the App on "acme" to their team
    And GitHub <fails> when asked for the App's events
    When the control plane checks which events the App is sent
    Then the line for its log is "could not check which events the GitHub App is sent, and tries again in a day: <why>"
    And `weft github repos` lists "acme/shop" and "acme/secret"

    Examples:
      | fails                 | why                              |
      | refuses the App's key | GitHub refused the App's own key |
      | does not answer       | timeout: global                  |
