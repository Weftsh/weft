Feature: Working on a project on my own machine
  `weft link` ties a folder to a project, so the everyday commands can leave the project out, and `weft dev`
  runs the app with the project's preview variables at a local URL named like its preview (decision 0033).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And a checkout of acme/shop on branch "feature/login" whose dev command prints PORT and API_URL

  Scenario: A folder linked to a project by name
    When I run `weft link shop` in the checkout
    Then the command succeeds
    And it prints "Linked this folder to shop"
    When I run `weft deploy --dry-run` in the checkout
    Then it prints "Would deploy main of shop"

  Scenario: Linking finds the project from the checkout's GitHub remote
    When I run `weft link` in the checkout
    Then it prints "Linked this folder to shop"

  Scenario: Linking finds the project of an app's folder also when the checkout is reached through a link
    Given I ran `weft projects create admin --repo acme/shop --root-directory apps/admin`
    When I run `weft link` in the checkout's folder "apps/admin", reached through a link
    Then it prints "Linked this folder to admin"

  Scenario Outline: Linking finds the project that names its folder by a link committed in the repository
    Given the checkout's "site" is a link to its folder "packages/site"
    And I ran `weft projects create named --repo acme/shop --root-directory site`
    And I ran `weft projects create real --repo acme/shop --root-directory packages/site`
    When I run `weft link` in the checkout's folder "<folder>"<way>
    Then it prints "Linked this folder to <project>"

    Examples:
      | folder        | way                       | project |
      | site          |                           | named   |
      | site          | , reached through a link  | named   |
      | packages/site |                           | real    |
      | packages/site | , reached through a link  | real    |

  Scenario: A folder reached by a link no project names is still the folder it leads to
    Given the checkout's "site" is a link to its folder "packages/site"
    And I ran `weft projects create real --repo acme/shop --root-directory packages/site`
    When I run `weft link` in the checkout's folder "site"
    Then it prints "Linked this folder to real"

  Scenario: A command left without a project, outside a linked folder, says what to do
    When I run `weft deploy` in an empty folder
    Then the command fails with exit code 3
    And it says "weft link"

  Scenario: The app runs with its preview variables, at a URL named like its preview
    Given I ran `weft env set shop API_URL https://staging.example.com --environment preview`
    And I ran `weft link shop` in the checkout
    When I run `weft dev` in the checkout
    Then the command succeeds
    And it prints "http://feature-login--shop.localhost"
    And it prints "API_URL=https://staging.example.com"
    And it prints "PORT="
