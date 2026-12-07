Feature: Apps keep serving while the control plane is down
  Each server keeps what the control plane last sent it: its routing table, and the keys that check who signed in
  to a preview. So a control plane that is down, restarting or out of reach takes no app offline and opens no
  preview to anyone it would not have opened it to. What needs the control plane waits until it is back: a deploy, a
  first sign-in, a change to who may open a preview.

  Background:
    Given the control plane is running with GitHub sign-in
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "Hello from the app"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    And I ran `weft members add octocat`
    And the server refreshes its routes

  Scenario: Production keeps serving, and a preview opens only to someone who signed in before
    When octocat opens "feature-login--shop.preview.test/" and signs in with GitHub
    And the control plane goes down
    And the server cannot reach the control plane
    Then the router on that server answers "shop.weft.test/anything" with "Hello from the app at /anything"
    And the router on that server asks for sign-in at "feature-login--shop.preview.test/"
    When octocat opens "feature-login--shop.preview.test/" again
    Then the browser shows "Hello from the app at /"

  Scenario: A deploy waits for the control plane, and the server carries on once it is back
    When the control plane goes down
    And I run `weft deploy shop`
    Then the command fails with exit code 7 saying "cannot reach the control plane"
    When the control plane comes back
    And the server refreshes its routes
    And I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/anything" with "Hello from the app at /anything"
