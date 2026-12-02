Feature: Bypass tokens
  CI, Playwright, webhooks and coding agents open a project's protected previews with a bypass token sent
  in a header. A token is shown once, kept only as a digest, works for one project, and stops working
  when revoked. Without one, previews stay closed.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>Preview</h1>' > dist/index.html" into "dist"
    And a server is connected

  Scenario: A bypass token opens a preview
    Given I ran `weft bypass create shop`
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When an agent opens "feature-login--shop.preview.test/" with the bypass token
    Then it gets "<h1>Preview</h1>"
    And someone without the token opening "feature-login--shop.preview.test/" is asked to sign in

  Scenario: A token of another project opens nothing
    Given I ran `weft projects create blog --repo acme/blog`
    And I ran `weft bypass create blog`
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When an agent opens "feature-login--shop.preview.test/" with the bypass token
    Then it is asked to sign in

  Scenario: A revoked token stops working
    Given I ran `weft bypass create shop`
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When I revoke that bypass token
    And the server takes its next job
    And an agent opens "feature-login--shop.preview.test/" with the bypass token
    Then it is asked to sign in

  Scenario: The control plane keeps only a digest
    When I run `weft bypass create shop`
    Then the token it printed is not stored anywhere in the control plane
