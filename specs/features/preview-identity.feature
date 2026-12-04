Feature: The app knows who opened its preview, and the log says who was let in
  The router lets into a preview only the people its project allows (decision 0014), and tells the app who each one
  is: a header, `x-weft-identity`, that the server signs and the app checks with the key it is given in
  `WEFT_IDENTITY_KEY`. A header a visitor sends in its place never reaches the app. Every allow and deny is in the
  project's logs, by the minute, from the process `access` (decision 0059).

  Background:
    Given the control plane is running with GitHub sign-in
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that says who it was told is looking
    And a server is connected
    And I ran `weft members add octocat`
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job

  Scenario: The app is told who signed in, in a header it can check with the key it was given
    When octocat opens "feature-login--shop.preview.test/" and signs in with GitHub
    Then the app was told octocat opened "feature-login--shop.preview.test", for a minute, signed with its key

  Scenario: A header a visitor makes up never reaches the app
    Given I ran `weft bypass create shop`
    And the server refreshes its routes
    When an agent opens "feature-login--shop.preview.test/" with the bypass token, saying it is "admin"
    Then the app was told nobody

  Scenario: Production that asks nobody tells the app nobody, whatever the visitor says
    Given I ran `weft deploy shop`
    And the server took its next job
    When a visitor opens "shop.weft.test/" saying it is "admin"
    Then the app was told nobody

  Scenario: Every allow and deny is in the project's logs, by the minute
    When octocat opens "feature-login--shop.preview.test/" and signs in with GitHub
    And monalisa opens "feature-login--shop.preview.test/" in another browser and signs in with GitHub
    And a program asks for "feature-login--shop.preview.test/" with no session
    And a minute passes on the server
    And the server takes its next job
    Then `weft logs shop` shows "sent a browser to sign in" from "access"
    And `weft logs shop` shows "allowed octocat (GitHub)" from "access"
    And `weft logs shop` shows "refused monalisa (GitHub)" from "access"
    And `weft logs shop` shows "refused a request with no session or token" from "access"
