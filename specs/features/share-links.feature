Feature: Share links
  A reviewer without GitHub opens a preview with a link someone on the team made: signed by the control plane,
  good for one project's previews until it runs out (seven days unless said, thirty at most). Share links work
  only for a project that lets them in, and turning them off stops every link at once (decision 0020). One link can
  be revoked alone, and the team sees each link it made: the branch, who made it and until when (decision 0186).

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

  Scenario: Revoking one share link stops it, in a browser that already opened it too, and the others go on working
    Given I ran `weft access allow shop share-links`
    And the server refreshes its routes
    And I ran `weft share shop --branch feature/login --days 3`
    And someone opened the share link in a browser
    And I ran `weft share shop --branch feature/login --days 5`
    When I revoke the first share link
    And the server refreshes its routes
    And someone opens "feature-login--shop.preview.test/" again
    Then the browser was never shown "The login preview"
    When someone else opens the first share link in a browser
    Then the browser was never shown "The login preview"
    When someone else opens the share link in a browser
    Then the browser shows "<h1>The login preview</h1>"

  Scenario: The project's logs name the share link each visitor came in by
    Given I ran `weft access allow shop share-links`
    And the server refreshes its routes
    And I ran `weft share shop --branch feature/login --days 3`
    When someone opens the share link in a browser
    And a minute passes on the server
    And the server takes its next job
    Then `weft logs shop` names the first share link from "access"

  Scenario: The team sees each share link it made, and who revoked one
    Given I ran `weft access allow shop share-links`
    And I ran `weft share shop --branch feature/login --days 3`
    And I ran `weft share shop --branch feature/login --days 5`
    And I revoked the first share link
    When I run `weft share-links list shop`
    Then it prints the first share link's id
    And it prints "feature/login"
    And it prints "made by the operator's token"
    And it prints "revoked by the operator's token"
    And `weft activity` prints "the operator's token: share_links.revoke"

  Scenario: A project with all the share links it may have is told when it can make the next, and what the way round opens
    Given I ran `weft access allow shop share-links`
    And shop has 749 share links that last 30 days
    And I ran `weft share shop --branch feature/login --days 3`
    When I run `weft share shop --branch feature/login`
    Then the command fails with exit code 6
    And it says "the project has 750 share links and may have no more"
    And it says "revoking one makes no room: the next can be made from 1970-01-05 00:01 UTC."
    And it says "that opens every preview of the project, and production where it asks for sign-in, until you take them off with `weft access deny`"
    When 4 days pass
    And I run `weft share shop --branch feature/login`
    Then the command succeeds

  Scenario: Revoking a link twice changes nothing, and a link of another project is not found
    Given I ran `weft access allow shop share-links`
    And I ran `weft projects create blog --repo acme/blog`
    And I ran `weft access allow blog share-links`
    And I ran `weft share shop --branch feature/login`
    And I revoked the first share link
    When I revoke the first share link again
    Then the command succeeds
    When I revoke the first share link as a link of blog
    Then the command fails with exit code 5
