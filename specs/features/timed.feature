@timed
Feature: Weft is quick to set up
  A fresh Ubuntu server connected over SSH runs Weft's agent within two minutes, and a fresh server self-hosting Weft
  serves its first deploy within ten (PRD, "Key flows" and "Cucumber features"). Timed on a fresh machine with this
  tree built as a release, and everything else as a person's server meets it: apt's packages downloaded, Postgres
  installed.

  This is run by tools/timed-test.sh, in the heavy suites (decision 0123), not with the other features: it installs
  Weft on the machine it runs on, as systemd services, so it needs a fresh server of its own, as each of GitHub's
  runners is.

  Scenario: Connecting a fresh Ubuntu server over SSH installs the agent in under 2 minutes
    Given a control plane, and a fresh Ubuntu server that takes SSH
    When the server is connected, its key added, and Weft installed on it over SSH
    Then its agent calls in, under 2 minutes after it was connected

  Scenario: Self-host on a fresh server reaches first deploy in under 10 minutes
    Given a fresh Ubuntu server with this release published
    When Weft is self-hosted on it in one command
    And a site is deployed to it from a folder
    Then the site answers on its address, under 10 minutes after self-hosting began
