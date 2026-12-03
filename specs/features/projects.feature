Feature: Projects
  A project is one GitHub repository deployed as one app. People and agents create and read projects
  with the `weft` CLI, which talks to the control plane's API.

  Background:
    Given the control plane is running

  Scenario: A new project gets its own production URL
    When I run `weft projects create shop --repo Acme/Shop`
    Then the command succeeds
    And it prints "https://shop.weft.test"
    And it prints "acme/shop"

  Scenario: Two projects cannot share a name, because a name is the project's address
    Given I ran `weft projects create shop --repo acme/shop`
    When I run `weft projects create shop --repo acme/other`
    Then the command fails with exit code 6
    And it says "shop is taken"

  Scenario: A name that would break URLs is refused with the rule to follow
    When I run `weft projects create "My Shop" --repo acme/shop`
    Then the command fails with exit code 3
    And it says "lowercase letters, digits and single hyphens"

  Scenario: An agent reads projects as JSON
    Given I ran `weft projects create shop --repo acme/shop`
    When I run `weft --json projects list`
    Then the command succeeds
    And it prints JSON listing a project named "shop"

  Scenario: Without the token, the API shows nothing
    When I run `weft projects list` with the token "not-the-token"
    Then the command fails with exit code 4

  Scenario: Every dashboard action has a CLI and MCP equivalent
    Then every operation in the contract has a CLI command and an MCP tool name

  Scenario: A project in a monorepo deploys from its root directory
    When I run `weft projects create site --repo acme/monorepo --root-directory web/site`
    Then the command succeeds
    And it prints "root    web/site"

  Scenario: The root directory is changed for the next deploy, or cleared
    Given I ran `weft projects create site --repo acme/monorepo`
    When I run `weft projects update site --root-directory apps/web/`
    Then the command succeeds
    And it prints "Updated site: from its next deploy"
    And it prints "root    apps/web"
    When I run `weft projects update site --root-directory ""`
    Then it prints "root    (the repository's root)"

  Scenario: A root directory that leaves the repository is refused
    When I run `weft projects create site --repo acme/monorepo --root-directory ../elsewhere`
    Then the command fails with exit code 3
    And it says "a directory inside the repository"
