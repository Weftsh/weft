Feature: Deployments
  Every deploy is an immutable revision. A ready build of the production branch goes live; promote and
  rollback move production between revisions without rebuilding anything.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: Deploying a branch gives it its own preview URL
    When I run `weft deploy shop --branch feature/login`
    Then the command succeeds
    And it prints "https://feature-login--shop.preview.test"
    And it prints "building"

  Scenario: A ready build of main goes live
    Given I ran `weft deploy shop`
    When a server reports the latest build succeeded
    Then production serves the latest deployment
    And `weft deployments list shop` marks it with "*"

  Scenario: A failed build leaves production as it was
    Given a deploy of main whose build succeeded
    And I ran `weft deploy shop`
    When a server reports the latest build failed
    Then production serves the first deployment

  Scenario: A preview never touches production
    Given a deploy of main whose build succeeded
    And I ran `weft deploy shop --branch feature/login`
    When a server reports the latest build succeeded
    Then production serves the first deployment

  Scenario: Rollback restores the previous revision with no rebuild
    Given a deploy of main whose build succeeded
    And a deploy of main whose build succeeded
    When I run `weft rollback shop`
    Then the command succeeds
    And production serves the first deployment
    And the project has 2 deployments

  Scenario: A failed deployment cannot be promoted
    Given I ran `weft deploy shop`
    And a server reports the latest build failed
    When I promote the latest deployment
    Then the command fails with exit code 6
    And it says "is not ready"

  Scenario: A branch or commit that git could take for an option is refused before anything is built
    When I run `weft deploy shop --commit="--upload-pack=touch /tmp/weft-pwned"`
    Then the command fails with exit code 3
    And it says "is not a commit id"
    When I run `weft deploy shop --branch="--upload-pack=touch /tmp/weft-pwned"`
    Then the command fails with exit code 3
    And it says "is not a branch name git allows"
    And the project has 0 deployments
