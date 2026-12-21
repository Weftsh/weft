Feature: Projects
  A project is one GitHub repository deployed as one app. People and agents create and read projects
  with the `weft` CLI, which talks to the control plane's API.

  Background:
    Given the control plane is running

  Scenario: A new project gets its own scoped production URL
    When I run `weft projects create shop --repo Acme/Shop`
    Then the command succeeds
    And it prints "https://shop-1757ems0.weft.test"
    And it prints "acme/shop"
    And it does not print "https://shop.weft.test"

  Scenario: Two projects in one team cannot share a name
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

  Scenario: A project sets build settings of its own, and an empty one clears it
    Given I ran `weft projects create site --repo acme/site`
    When I run `weft projects update site --build-command "npm run export" --output-directory out`
    Then the command succeeds
    And it prints "build   npm run export"
    And it prints "output  out"
    When I run `weft projects update site --build-command ""`
    Then it prints "build   (the repository's or its framework's)"
    And it prints "output  out"

  Scenario: An output directory that leaves the project is refused
    Given I ran `weft projects create site --repo acme/site`
    When I run `weft projects update site --output-directory ../../etc`
    Then the command fails with exit code 3
    And it says "a directory inside the project's"

  Scenario: The repository's vercel.json wins over the project's build settings, and says so
    Given I ran `weft projects create site --repo acme/site`
    And the repository acme/site builds with "mkdir -p dist && echo '<h1>Site</h1>' > dist/index.html" into "dist"
    And I ran `weft projects update site --build-command "exit 1" --output-directory nowhere`
    And a server is connected
    When I run `weft deploy site`
    And the server takes its next job
    Then the router on that server answers "site.weft.test/" with "<h1>Site</h1>"
    When I run `weft deployments list site`
    Then it prints "warning: vercel.json: buildCommand: set here, so the project's build command `exit 1` is not used"
    And it prints "warning: vercel.json: outputDirectory: set here, so the project's output directory `nowhere` is not used"

  Scenario: A repository with no vercel.json builds with the project's own settings
    Given I ran `weft projects create site --repo acme/site`
    And the repository acme/site holds nothing but a README
    And I ran `weft projects update site --build-command "mkdir -p out && echo '<h1>Mine</h1>' > out/index.html" --output-directory out`
    And a server is connected
    When I run `weft deploy site`
    And the server takes its next job
    Then the router on that server answers "site.weft.test/" with "<h1>Mine</h1>"
