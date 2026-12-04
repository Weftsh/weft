Feature: The production branch
  Each project names the branch whose deploys go to production: the one given when it is made, else its
  repository's default branch when the team's installation of Weft's GitHub App covers it, else `main`, and it can
  be changed later. Every other branch deploys a preview. A deploy is production's or a preview's from the moment it is
  made, so a new production branch applies from the next deploy, and a build already under way stays what it was
  made as (decision 0065).

  Background:
    Given the control plane is running

  Scenario: A project whose branch is master deploys master to production
    Given I ran `weft projects create shop --repo acme/shop --production-branch master`
    When I run `weft deploy shop --dry-run`
    Then it prints "Would deploy master of shop to production"
    When I run `weft deploy shop`
    Then the command succeeds
    When a server reports the latest build succeeded
    Then production serves the latest deployment

  Scenario: main deploys a preview once another branch is production's
    Given I ran `weft projects create shop --repo acme/shop --production-branch master`
    When I run `weft deploy shop --branch main`
    Then it prints "https://main--shop.preview.test"
    When a server reports the latest build succeeded
    Then production serves nothing yet

  Scenario: A new production branch applies from the next deploy, and a preview under way stays a preview
    Given I ran `weft projects create shop --repo acme/shop`
    And a deploy of main whose build succeeded
    And I ran `weft deploy shop --branch release`
    When I run `weft projects update shop --production-branch release`
    Then the command succeeds
    And it prints "branch  release"
    When a server reports the latest build succeeded
    Then production serves the first deployment
    When I run `weft deploy shop`
    Then it prints "Deploying shop (release)"
    When a server reports the latest build succeeded
    Then production serves the latest deployment

  Scenario: An agent token for previews cannot deploy the production branch, whatever it is called
    Given I ran `weft projects create shop --repo acme/shop --production-branch release`
    And I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft deploy shop --branch main`
    Then the command succeeds
    When the agent runs `weft deploy shop --branch release`
    Then the command fails with exit code 4
    And it says "reaches the previews of shop only"
    When the agent runs `weft projects update shop --production-branch main`
    Then the command fails with exit code 4

  Scenario: A production branch git could take for an option is refused
    When I run `weft projects create shop --repo acme/shop --production-branch="--upload-pack=touch /tmp/weft-pwned"`
    Then the command fails with exit code 3
    And it says "is not a branch name git allows"
