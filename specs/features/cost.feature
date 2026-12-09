@cost
Feature: The control plane costs under $0.25 a month for each server connected to it
  Weft's own cost is the control plane: every customer's server calls it, all day, to claim builds, read its routing
  table and send what its apps did (PRD, "Success metrics"). Measured on this tree built as a release and run as the
  hosted control plane runs it, on Postgres, with real agents and routers serving real apps, and priced as if the control
  plane and its database had machines of their own.

  This is run by tools/cost-test.sh, in the heavy suites (decision 0162), not with the other features: it builds the
  binaries optimised, as the hosted control plane runs them, and measures for ten minutes.

  Scenario: Forty busy servers cost the control plane and its database under $0.25 a month each
    Given Weft built as a release and running on Postgres
    And forty servers connected, each an agent and a router serving an app of its own
    When each app is asked once a second for ten minutes, once they have settled
    Then the control plane and its database cost under $0.25 a month for each server, priced on DigitalOcean
    And every visit was answered by its app
