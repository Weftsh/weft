@timed
Feature: Weft is quick to set up
  A fresh Ubuntu server connected over SSH runs Weft's agent within two minutes, and a fresh server self-hosting Weft
  serves its first deploy within ten (PRD, "Key flows" and "Cucumber features"). A server connected over SSH serves a
  Next.js app at its first live URL within five minutes, and a later deploy of it is live within three (PRD, "Goals",
  and Phase 1's gate). Timed on a fresh machine with this tree built as a release, and everything else as a person's
  server meets it: apt's packages downloaded, Postgres installed, and an app's Node and npm packages fetched from the
  internet and built on the server from nothing. A self-hoster then moves to the next release, and back to the one
  before, by running the same script again with the release named, while visitors keep asking for the site (decision
  0175), and changes its secret key with the same script (decision 0176); those parts are not timed.

  This is run by tools/timed-test.sh, in the heavy suites (decision 0123), not with the other features: it installs
  Weft on the machine it runs on, as systemd services, so it needs a fresh server of its own, as each of GitHub's
  runners is.

  Scenario: Connecting a fresh Ubuntu server over SSH installs the agent in under 2 minutes
    Given a control plane, and a fresh Ubuntu server that takes SSH
    When the server is connected, its key added, and Weft installed on it over SSH
    Then its agent calls in, under 2 minutes after it was connected

  Scenario: Connecting a fresh server takes a Next.js app to its first live URL in under 5 minutes
    Given a control plane, and a fresh Ubuntu server that takes SSH
    When the server is connected, its key added, and Weft installed on it over SSH
    And a Next.js app is deployed to it
    Then the app answers on its address, under 5 minutes after the server was connected

  Scenario: A later deploy of a Next.js app is live in under 3 minutes
    Given a Next.js app that Weft built and serves, on a server it installed
    When a change to it is deployed
    Then the change answers on its address, under 3 minutes after it was deployed

  Scenario: Self-host on a fresh server reaches first deploy in under 10 minutes
    Given a fresh Ubuntu server with this release published
    When Weft is self-hosted on it in one command
    And a site is deployed to it from a folder
    Then the site answers on its address, under 10 minutes after self-hosting began

  Scenario: A self-hosted Weft upgrades and goes back with one command each, every visitor answered
    Given a self-hosted Weft serving a site, with visitors on it
    When it is upgraded by running the self-host script again, naming the next release
    Then its control plane, agent and router run the next release, and the site answers
    When it is put back by running the self-host script again, naming the release before
    Then its control plane, agent and router run the release before, and the site answers to the same token
    And every visitor was answered, through the upgrade and going back

  Scenario: A self-hosted Weft changes its secret key with one command, every visitor answered
    Given a self-hosted Weft serving a site, with a variable set and visitors on it
    When its secret key is changed by running the self-host script with rotate-secret-key
    Then its control plane seals under a new key beside the old one, and names the site's deployment to deploy again
    When the site is deployed again and the script is run once more
    Then the key before is gone, the variable reads back, and this server is online on its new key
    And every visitor was answered, through the change of key
