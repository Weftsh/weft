Feature: Share links
  A reviewer without GitHub opens a preview with a link someone on the team made: signed by the control plane,
  good for one project's previews until it runs out (seven days unless said, thirty at most). Share links work
  only for a project that lets them in, and turning them off stops every link at once (decision 0020).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p dist && echo '<h1>The login preview</h1>' > dist/index.html" into "dist"
    And a server is connected
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job

  Scenario: A share link opens a branch's preview for someone without GitHub
    Given I ran `weft access allow shop share-links`
    And the server refreshes its routes
    And I ran `weft share shop --branch feature/login --days 3`
    When someone opens the share link in a browser
    Then the browser shows "<h1>The login preview</h1>"
    And the browser is still on "feature-login--shop.preview.test/"

  Scenario: A share link stops working when it runs out
    Given I ran `weft access allow shop share-links`
    And the server refreshes its routes
    And I ran `weft share shop --branch feature/login --days 3`
    When 4 days pass
    And someone opens the share link in a browser
    Then the browser was never shown "The login preview"

  Scenario: Turning share links off stops every link at once
    Given I ran `weft access allow shop share-links`
    And the server refreshes its routes
    And I ran `weft share shop --branch feature/login`
    And someone opened the share link in a browser
    When I run `weft access deny shop share-links`
    And the server refreshes its routes
    And someone opens "feature-login--shop.preview.test/" again
    Then the browser was never shown "The login preview"

  Scenario: A project that does not let share links in makes none
    When I run `weft share shop --branch feature/login`
    Then the command fails with exit code 6
    And it says "weft access allow shop share-links"
