Feature: Deploy on push
  A push to GitHub deploys the pushed branch at its commit: the project's production branch goes live once it is
  ready, any other branch gets its preview. GitHub signs every delivery with the webhook secret; a delivery that is unsigned, or
  signed with anything else, is refused and deploys nothing.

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
