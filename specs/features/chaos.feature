@chaos
Feature: Apps keep serving through outages
  A server mostly runs on its own: it keeps what the control plane last sent it and runs its apps from that, and
  keeps its builds in the team's bucket when it can. So the control plane going down, the bucket going out of reach,
  the network between them failing, or the server itself restarting takes no app offline for longer than a server
  takes to start, and each part carries on by itself once what it lost is back.

  This is run by tools/chaos-test.sh, in the heavy suites (decision 0121), not with the other features: it cuts real
  connections and waits out real time limits, which takes longer than a push may.

  Scenario: Every outage passes with every app serving
    Given Weft running with the team's bucket, a static site, an app and its protected preview, and visitors on the site and the app
    When the control plane stops
    Then the site and the app answer every visitor, and the preview still asks who you are
    When the control plane starts again
    Then the server calls in again, and a deploy of the app serves its new answer
    When the team's bucket stops answering
    Then a deploy of the app still builds and serves, its build waiting on the server
    When the bucket answers again
    Then the build made while it was away reaches it
    When the server is cut off from the control plane
    Then the server is shown offline, and the site and the app answer every visitor
    When the network between them is whole again
    Then the server calls in again, and a deploy of the app serves its new answer
    And every visitor until then was answered by the app they asked for
    When the server restarts while the control plane is down, everything on it killed at once
    Then the site and the app answer again, and the preview still asks who you are
    And once the control plane is back, the server calls in, and a deploy of the app serves its new answer
