Feature: Previews behind GitHub sign-in
  A preview opens for the people its project allows (the team's members by default), signed in with GitHub,
  and for nobody else (decision 0014). The router decides every request itself, from what the control plane
  signed and the latest routing table, which the server refreshes every few seconds: nothing reaches the app
  before that.

  Background:
    Given the control plane is running with GitHub sign-in
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>The login preview</h1>' > dist/index.html" into "dist"
    And a server is connected
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job

  Scenario: A team member signs in with GitHub and sees the preview
    Given I ran `weft members add octocat`
    And the server refreshes its routes
    When octocat opens "feature-login--shop.preview.test/" and signs in with GitHub
    Then the browser shows "<h1>The login preview</h1>"
    And the browser is still on "feature-login--shop.preview.test/"

  Scenario: Someone outside the team is told no, and never reaches the app
    When monalisa opens "feature-login--shop.preview.test/" and signs in with GitHub
    Then the browser is told "monalisa is not allowed to open this preview"
    And the browser was never shown "The login preview"

  Scenario: Removing a member closes the preview to them on the router's next refresh
    Given I ran `weft members add octocat`
    And the server refreshes its routes
    And octocat opened "feature-login--shop.preview.test/" and signed in with GitHub
    When I run `weft members remove octocat`
    And the server refreshes its routes
    And octocat opens "feature-login--shop.preview.test/" again
    Then the browser was never shown "The login preview"

  Scenario: A sign-in link that leaks opens nothing in another browser
    Given I ran `weft members add octocat`
    When octocat's link back to "feature-login--shop.preview.test/" is opened in another browser
    Then that browser is not shown the preview

  Scenario: A session for one preview does not open another
    Given I ran `weft members add octocat`
    And I ran `weft deploy shop`
    And the server took its next job
    And octocat opened "feature-login--shop.preview.test/" and signed in with GitHub
    When that preview's cookie alone is sent to "main--shop.preview.test/" from another browser
    Then that browser is not shown the preview

  Scenario: A program without a browser is told how to get in
    When a program asks for "feature-login--shop.preview.test/" with no session
    Then it gets 401, saying "sign in with GitHub" and "x-weft-protection-bypass"
