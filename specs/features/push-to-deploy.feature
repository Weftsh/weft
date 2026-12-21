Feature: Deploy on push
  A push to GitHub deploys the pushed branch at its commit: the project's production branch goes live once it is
  ready, any other branch gets its preview. GitHub signs every delivery with the webhook secret; a delivery that is unsigned, or
  signed with anything else, is refused and deploys nothing. The project's own vercel.json may skip a push, as on
  Vercel: a branch whose deploys `git.deploymentEnabled` turns off, or one its `ignoreCommand` exits 0 for, told
  the commit the branch last went live with, what the pushed commit says of itself and what GitHub says of the push: the
  repository's id, the login of the commit's author and the pull request open from the branch (decision 0142). A deploy
  someone asks for builds whatever they say. A project can turn auto-deploy off so every push is skipped while a
  deploy someone asks for still builds (decision 0203).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A push deploys the branch at its commit
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then GitHub's delivery is accepted
    And `weft deployments list shop` shows "feature/login" building

  Scenario: A delivery GitHub did not sign is refused
    When someone delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop signed with another secret
    Then the delivery is refused with status 401
    And shop has 0 deployments

  Scenario: A push GitHub delivers twice deploys once
    When GitHub delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And GitHub delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then shop has 1 deployment

  Scenario: Pushes that build nothing deploy nothing
    When GitHub delivers a push of tag "v1.0.0" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And GitHub delivers the deletion of branch "old-feature" to acme/shop
    And GitHub delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/other
    Then shop has 0 deployments

  Scenario: A branch whose deploys vercel.json turns off is skipped, and main still goes live
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "true", "git": { "deploymentEnabled": { "docs/*": false } } }
      """
    And a server is connected
    When GitHub delivers a push of "docs/intro" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    Then `weft deployments list shop` shows the latest deployment as "skipped"
    And `weft deployments list shop` says "skipped: vercel.json's git.deploymentEnabled turns off deploys of `docs/intro`"
    And nothing is in production
    When GitHub delivers a push of "main" at commit "2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e" to acme/shop
    And the server takes its next job
    Then production serves the latest deployment

  Scenario: The ignoreCommand skips the push it exits 0 for and builds the others
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "true", "ignoreCommand": "[ \"$VERCEL_GIT_COMMIT_REF\" = wip ]" }
      """
    And a server is connected
    When GitHub delivers a push of "wip" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    Then `weft deployments list shop` shows the latest deployment as "skipped"
    And `weft deployments list shop` says "exited 0: vercel.json's ignoreCommand skips this deploy"
    When GitHub delivers a push of "main" at commit "2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e" to acme/shop
    And the server takes its next job
    Then production serves the latest deployment

  Scenario: The ignoreCommand is told the commit its branch last went live with
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "true", "ignoreCommand": "[ \"$VERCEL_GIT_PREVIOUS_SHA\" = 1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d ]" }
      """
    And a server is connected
    When GitHub delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    Then production serves the latest deployment
    When GitHub delivers a push of "main" at commit "2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e" to acme/shop
    And the server takes its next job
    Then `weft deployments list shop` shows the latest deployment as "skipped"

  Scenario: The ignoreCommand reads what the pushed commit says, as a deploy is skipped on Vercel
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "true", "ignoreCommand": "echo \"$VERCEL_GIT_COMMIT_MESSAGE\" | grep -qF '[skip deploy]'" }
      """
    And a server is connected
    When GitHub delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" by "Ada Lovelace" saying "Fix a typo [skip deploy]" to acme/shop
    And the server takes its next job
    Then `weft deployments list shop` shows the latest deployment as "skipped"
    When GitHub delivers a push of "main" at commit "2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e" by "Ada Lovelace" saying "Fix the cart" to acme/shop
    And the server takes its next job
    Then production serves the latest deployment

  Scenario: A push's build is told GitHub's ids for the repository and the commit's author
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "mkdir -p public && echo \"$VERCEL_GIT_REPO_ID $VERCEL_GIT_COMMIT_AUTHOR_LOGIN pr=$VERCEL_GIT_PULL_REQUEST_ID.\" > public/env.txt", "outputDirectory": "public" }
      """
    And a server is connected
    When GitHub delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" by GitHub user "ada" to acme/shop, repository 117716146
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/env.txt" with "117716146 ada pr=."

  Scenario: The ignoreCommand is told the pull request open from the pushed branch
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "true", "ignoreCommand": "[ \"$VERCEL_GIT_PULL_REQUEST_ID\" = 7 ]" }
      """
    And pull request #7 from "feature/login" is open on acme/shop
    And a server is connected
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" by GitHub user "ada" to acme/shop, repository 117716146
    And the server takes its next job
    Then `weft deployments list shop` shows the latest deployment as "skipped"
    When GitHub delivers a push of "feature/other" at commit "2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e" by GitHub user "ada" to acme/shop, repository 117716146
    And the server takes its next job
    Then the server built it and reported back

  Scenario: A deploy that is not a push keeps what GitHub said of its commit
    Given the repository acme/shop is an app that answers with its VERCEL_GIT_COMMIT_AUTHOR_LOGIN variable
    And a server is connected
    When GitHub delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" by GitHub user "ada" to acme/shop, repository 117716146
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "ada at /"
    When I run `weft env set shop GREETING hello`
    And the server takes its next job
    Then shop has 2 deployments
    And the router on that server answers "shop.weft.test/" with "ada at /"

  Scenario: A deploy someone asks for builds whatever vercel.json says of pushes
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "true", "ignoreCommand": "true", "git": { "deploymentEnabled": false } }
      """
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And production serves the latest deployment

  Scenario: Branch previews off skips a non-production push and still deploys main
    Given I ran `weft projects update shop --branch-previews off`
    And a server is connected
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then GitHub's delivery is accepted
    And shop has 0 deployments
    And `weft activity` says once "skipped a push to feature/login of shop"
    When GitHub delivers a push of "main" at commit "2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e" to acme/shop
    And the server takes its next job
    Then production serves the latest deployment

  Scenario: Auto-deploy off skips every push and a manual deploy still builds
    Given I ran `weft projects update shop --auto-deploy off`
    And a server is connected
    When GitHub delivers a push of "main" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then GitHub's delivery is accepted
    And shop has 0 deployments
    And `weft activity` says once "skipped a push to main of shop"
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And production serves the latest deployment
