Feature: A removed preview stays away until its branch is deployed again
  `weft previews remove`, `POST /v1/projects/{name}/previews/remove` or an agent's `remove_preview` removes a branch's
  preview at once. It is stopped on its server, and nothing brings it back but a deploy of its branch: a push, of
  the commit it was built from too, or a deploy someone asks for (decision 0258). Then it is there in full, at the address
  it had. What waited to be built for it is not built, and nobody is told that a deploy failed. What production serves, or
  can be rolled back to, is never touched, and its deployments and their build logs stay listed. Its server deletes its
  build within a quarter of an hour, and gives the disk back. The team's bucket lets go of it too, and of what its app
  cached.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    And I ran `weft bypass create shop`

  Scenario: A person removes the preview of a branch with two deployments
    Given the repository acme/shop is an app whose build prints "built for the preview"
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When I run `weft previews remove shop feature/login`
    Then the command succeeds
    And it prints "Removed the preview of feature/login: 2 deployments."
    When the server refreshes its routes
    Then the router on that server answers "feature-login--shop.preview.test/" with status 404
    And the server runs no process for shop
    And `weft deployments list shop` shows 2 deployments removed by "the operator's token", with no address
    And the build log of each deployment of shop shows "built for the preview"
    When I run `weft previews remove shop feature/login`
    Then the command succeeds
    And it prints "The preview of feature/login was removed already."

  Scenario: The server deletes the build of a removed preview, and keeps production's
    Given I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When I run `weft previews remove shop feature/login`
    And the server has stopped deployment 2 and looks for builds that are gone
    Then the server holds nothing of deployment 2
    And the server holds the build of deployment 1
    And the router on that server answers "shop.weft.test/hello" with "Hello from the app at /hello"

  Scenario: The team's bucket lets go of a removed preview's build, and keeps production's
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And the bucket comes to hold the builds of deployments 1 and 2
    When the control plane looks for what the buckets hold of removed previews
    Then the bucket holds the build of deployment 2
    When I run `weft previews remove shop feature/login`
    And the control plane looks for what the buckets hold of removed previews
    Then the bucket holds nothing of deployment 2
    And the bucket holds the build of deployment 1

  Scenario: A frozen preview is removed, and its server keeps nothing of it to wake
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And nobody opens anything on the server for 16 minutes
    When I run `weft previews remove shop feature/login`
    And the server refreshes its routes
    Then the server keeps nothing frozen of prj_1
    And the router on that server answers "feature-login--shop.preview.test/" with status 404
    And the server runs no process for shop

  Scenario: Production serves what it served and rolls back, though the preview it was promoted from is removed
    Given I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And I promote deployment 2
    And the server took its next job
    When I run `weft previews remove shop feature/login`
    Then it prints "Removed the preview of feature/login: 1 deployment."
    When the server refreshes its routes
    Then production serves deployment 3
    And the router on that server answers "shop.weft.test/hello" with "Hello from the app at /hello"
    And the router on that server answers "feature-login--shop.preview.test/" with status 404
    When I run `weft rollback shop`
    Then the command succeeds
    And production serves deployment 1

  Scenario: What a former production branch deployed stays for production, and only leaves the branch's address
    Given a deploy of main whose build succeeded
    And a deploy of main whose build succeeded
    And I ran `weft projects update shop --production-branch develop`
    When I run `weft previews remove shop main`
    Then it says of deployments 2 and 1 that each stays for production
    And `weft deployments list shop` marks it with "*"
    And production serves deployment 2
    When I run `weft rollback shop`
    Then the command succeeds
    And production serves deployment 1

  Scenario: The production branch has no preview to remove, and a branch never deployed neither
    Given a deploy of main whose build succeeded
    When I run `weft previews remove shop main`
    Then the command fails with exit code 6
    And it says "main is the project's production branch, which has no preview to remove"
    When I run `weft previews remove shop feature/nope`
    Then the command fails with exit code 5
    And it says "the project never deployed the branch feature/nope"

  Scenario: An agent removes one with its MCP tool
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When an agent sends these messages to `weft mcp`
      """
      {"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"remove_preview","arguments":{"name":"shop","branch":"feature/login"}}}
      """
    Then every answer succeeded
    And `weft deployments list shop` shows 1 deployment removed by "the operator's token", with no address
    When the server refreshes its routes
    Then the server runs no process for shop

  Scenario: The comment on its pull request says that it was removed, and links to nothing
    Given pull request #7 from "feature/login" is open on acme/shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then pull request #7 has one comment from Weft saying "https://feature-login--shop.preview.test"
    When I run `weft previews remove shop feature/login`
    Then pull request #7 has one comment from Weft saying "| Removed |"
    And pull request #7's comment from Weft does not say "https://"

  Scenario: A push of the commit it was built from brings it back at the same address
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    When I run `weft previews remove shop feature/login`
    And the server refreshes its routes
    Then the server runs no process for shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then shop has 2 deployments
    When the server takes its next job
    And an agent opens "feature-login--shop.preview.test/hello" with the bypass token
    Then it gets "Hello from the app at /hello"

  Scenario: A changed variable does not bring it back
    Given I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When the preview of feature/login is removed
    And I run `weft env set shop GREETING hello`
    Then shop has 1 deployment
    And it does not print "feature/login"

  Scenario: A build that waits as its preview is removed is not built
    Given I ran `weft deploy shop --branch feature/login`
    When the preview of feature/login is removed
    And the server takes its next job
    Then the server had nothing to do
    And `weft deployments list shop` shows the latest deployment as "removed"
    And `weft deployments list shop` says "skipped: its preview was removed before it was built"

  Scenario: A preview removed while it is built is stopped once its build has ended
    Given I ran `weft deploy shop --branch feature/login`
    When the preview of feature/login is removed while the server builds it
    And the server refreshes its routes
    Then the server runs no process for shop
    And `weft deployments list shop` shows the latest deployment as "removed"
    And the API still gives the latest deployment of shop as "ready"
