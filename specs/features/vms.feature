@vms
Feature: Weft runs on every system it supports
  Weft supports Ubuntu 24.04 or later and Debian 13 or later (decision 0091). Before each release it is tried on a
  fresh virtual machine of each, made from that system's own cloud image, the whole way a server meets Weft: installed
  over SSH, an app built and served through its router, another built from its Dockerfile, a
  branch's preview drawn by Chrome, the first frozen once nobody opens it, and woken by the next visitor:
  from its snapshot where the system has CRIU, which the install puts in (decision 0132).

  This is run by tools/vm-test.sh, once for each system, in the heavy suites (decision 0124), not with the other
  features: it boots a machine and installs what a server installs, which takes longer than a push may.

  Scenario: A fresh server of a supported system runs an app from install to wake
    Given a control plane, and a fresh virtual machine of a supported system that takes Weft's key over SSH
    When Weft is installed on it over SSH
    Then its agent calls in
    When an app is deployed to it
    Then the app answers through the server's router, from a container of its own held to its limits
    When an app with a Dockerfile is deployed to it
    Then the server builds its image, a step of it on the internet, and the app answers from it
    When a branch is deployed to it
    Then the server draws the preview's screenshot in its own Chrome, and serves it as a PNG
    When nobody opens the app for a minute
    Then the app is frozen
    When a visitor opens it
    Then the app wakes and answers them
    And where the system has CRIU, it wakes as the process it was, restored from its snapshot
