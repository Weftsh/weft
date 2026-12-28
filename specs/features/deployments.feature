Feature: Deployments
  Every deploy is an immutable revision. A ready build of the production branch goes live if it is newer than
  what production serves; promote and rollback move production between revisions without rebuilding anything,
  and a rollback holds until someone promotes a deployment (decision 0040). One whose preview was removed goes to
  production only as long as production serves it or can be rolled back to it (decision 0258).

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

  Scenario: A deploy right after another waits for nothing the server still has to say of the last one
    Given the repository acme/shop is an app that answers "v1"
    And a server is connected and waiting for work
    And the control plane answers nothing the server says of its apps
    When I run `weft deploy shop`
    Then the router comes to serve "v1" at "shop.weft.test/"
    When the repository acme/shop changes to answer "v2"
    And I run `weft deploy shop`
    Then the router comes to serve "v2" at "shop.weft.test/"
    And what the server says of its apps still waits for an answer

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

  Scenario: An earlier deploy whose build finishes last does not replace a newer one
    Given I ran `weft deploy shop`
    And I ran `weft deploy shop`
    When a server reports deployment 2's build succeeded
    And a server reports deployment 1's build succeeded
    Then production serves deployment 2
    And the project has 2 deployments

  Scenario: After a rollback, builds that finish wait until someone promotes one
    Given a deploy of main whose build succeeded
    And a deploy of main whose build succeeded
    And I ran `weft deploy shop`
    When I run `weft rollback shop`
    And a server reports deployment 3's build succeeded
    Then production serves deployment 1
    And `weft deployments list shop` says "production was rolled back: new deploys wait until you promote one"
    When I promote deployment 3
    Then the command succeeds
    And production serves deployment 3
    When I run `weft deploy shop`
    And a server reports deployment 4's build succeeded
    Then production serves deployment 4

  Scenario: A preview promoted again after a newer deploy of production goes live all the same
    Given a deploy of main whose build succeeded
    And I ran `weft deploy shop --branch feature/login --commit 1a2b3c4d5e6f1a2b3c4d5e6f1a2b3c4d5e6f1a2b`
    And a server reports deployment 2's build succeeded
    And I promote deployment 2
    And I ran `weft deploy shop`
    When I promote deployment 2
    Then it prints "building feature/login again as production's"
    And the project has 5 deployments
    When a server reports deployment 3's build succeeded
    And a server reports deployment 4's build succeeded
    And a server reports deployment 5's build succeeded
    Then production serves deployment 5

  Scenario: Rollback passes over a preview that production served before decision 0248
    Given a deploy of main whose build succeeded
    And I ran `weft deploy shop --branch feature/login --commit 1a2b3c4d5e6f1a2b3c4d5e6f1a2b3c4d5e6f1a2b`
    And a server reports deployment 2's build succeeded
    And production is pointed at deployment 2 itself, as before decision 0248
    And I promote deployment 2
    And a server reports deployment 3's build succeeded
    When I run `weft rollback shop`
    Then the command succeeds
    And production serves the first deployment

  Scenario: A failed deployment cannot be promoted
    Given I ran `weft deploy shop`
    And a server reports the latest build failed
    When I promote the latest deployment
    Then the command fails with exit code 6
    And it says "is not ready"

  Scenario: A deployment whose preview was removed cannot be promoted, and says to deploy its branch again
    Given a deploy of main whose build succeeded
    And I ran `weft deploy shop --branch feature/login --commit 1a2b3c4d5e6f1a2b3c4d5e6f1a2b3c4d5e6f1a2b`
    And a server reports deployment 2's build succeeded
    And the deployments of feature/login were removed
    When I promote deployment 2
    Then the command fails with exit code 6
    And it says "its preview was removed"
    And it says "deploy the branch again, then promote that deployment"
    When an agent sends these messages to `weft mcp`
      """
      {"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"promote_deployment","arguments":{"name":"shop","id":"rev_4"}}}
      """
    Then the answer is a tool error saying "deployment rev_4 cannot go to production: its preview was removed, and its build may be deleted at any moment. To have it back, deploy the branch again, then promote that deployment (conflict)"
    And production serves deployment 1
    And the project has 2 deployments

  Scenario: Production goes back to a removed deployment as long as it can be rolled back to
    Given a deploy of main whose build succeeded
    And a deploy of main whose build succeeded
    And the deployments of main were removed
    Then production serves deployment 2
    When I promote deployment 1
    Then the command succeeds
    And production serves deployment 1
    When I run `weft rollback shop`
    Then the command succeeds
    And production serves deployment 2
    When I run `weft rollback shop`
    And I promote deployment 2
    Then the command fails with exit code 6
    And it says "its preview was removed"
    And production serves deployment 1

  Scenario: A branch or commit that git could take for an option is refused before anything is built
    When I run `weft deploy shop --commit="--upload-pack=touch /tmp/weft-pwned"`
    Then the command fails with exit code 3
    And it says "is not a commit id"
    When I run `weft deploy shop --branch="--upload-pack=touch /tmp/weft-pwned"`
    Then the command fails with exit code 3
    And it says "is not a branch name git allows"
    And the project has 0 deployments

  Scenario: A dry run says what a deploy would do, and deploys nothing
    Given another server, srv_big, with 8192 MB calls in
    And I ran `weft env set shop API_URL https://staging.example.com --environment preview`
    When I run `weft deploy shop --branch feature/login --dry-run`
    Then the command succeeds
    And it prints "Would deploy feature/login of shop as a preview, on srv_big"
    And it prints "https://feature-login--shop.preview.test"
    And it prints "API_URL"
    And it prints "Nothing was deployed."
    And the project has 0 deployments

  Scenario: A dry run of the production branch says what it would replace
    Given a deploy of main whose build succeeded
    When I run `weft deploy shop --dry-run`
    Then it prints "goes live at https://shop.weft.test when its build is ready, in place of rev_2"
    And the project has 1 deployments

  Scenario: A dry run says why a deploy would wait, and refuses what a deploy would refuse
    When I run `weft deploy shop --dry-run`
    Then it prints "It would wait: no server yet: connect one"
    When I run `weft deploy shop --commit=abc1234 --dry-run`
    Then the command fails with exit code 3
    And it says "is not a commit id"
    And the project has 0 deployments
