Feature: A server that lost an app's build builds it again
  An app runs on the server it is placed on, which builds it (decision 0024). A server that comes back with a
  new data folder (a disk replaced, the server reinstalled) still has apps placed on it: it says which routed
  revisions it has no build for, and builds each again from the commit it was first built from, so it serves
  the same code, and the deployment stays as it was (decision 0036). A rebuild that fails is asked for again
  ten minutes later, and never twice at once (decision 0039).

  Scenario: A server with a new data folder builds its apps again from the same commit
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "v1"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the repository acme/shop changes to answer "v2"
    When the server starts again with a new data folder
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "v1 at /"
    And shop still has one deployment, and production serves it

  Scenario: A rebuild that failed is tried again ten minutes later
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "v1"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the server starts again with a new data folder
    And the repository acme/shop cannot be reached
    And the server takes its next job
    Then the server's build failed
    When the repository acme/shop can be reached again
    And the server takes its next job
    Then the server had nothing to do
    When 10 minutes pass
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "v1 at /"
    And shop still has one deployment, and production serves it
