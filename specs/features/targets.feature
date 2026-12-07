@load
Feature: Weft keeps the targets it promises, under load
  The router adds little to each request, a frozen app wakes quickly however many visitors arrive at once, and the
  agent stays small on a customer's server (PRD, "Success metrics"). Measured on this tree built as a release and run
  as a server runs it, with real apps.

  This is run by tools/load-test.sh, in the heavy suites (decision 0118), not with the other features: it builds the
  binaries optimised, as servers run them, and spends minutes waiting for an app to freeze.

  Scenario: The router's overhead, a wake storm and the agent's memory stay within the PRD's targets
    Given Weft built as a release and running, with a static site and several apps deployed
    When an app is asked directly and through the router, one request at a time and sixteen at a time
    Then the router adds under 10 ms to its answers at the 95th percentile, at both
    And the static site answers in under 10 ms at the 95th percentile
    When the app freezes and fifty visitors arrive at once, three times over
    Then every visitor is answered by the app, 95 in 100 of them within 2 s
    And the agent's resident memory stayed under 50 MB all through, its builds included
