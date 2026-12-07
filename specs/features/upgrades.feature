@upgrade
Feature: Upgrading Weft keeps every app serving
  A server installed at one release moves to the next on its own: its agent takes the release the control plane
  names, checked against Weft's key, and its router follows. The control plane's operator upgrades it, and its
  database migrates as it starts. Through all of it, every visitor to every app is answered.

  This is run by tools/upgrade-test.sh, in the heavy suites (decision 0116), not with the other features: it builds
  the releases before this one and runs each as a server runs it, which takes longer than a push may.

  Scenario: Upgrading from N-1 to N keeps every app serving
    Given Weft installed at release N-2, with a static site and an app deployed and visitors on both
    When its control plane is upgraded to N-1, and then to N, each migrating the database
    Then the control plane before still answers and writes on the migrated database, and starts again on it
    And the agent takes each release itself and starts again from it, its apps serving
    And the router moves to each release that the one before can hand over to
    And an app deployed again on N serves its new answer
    And every visitor was answered by the app they asked for
