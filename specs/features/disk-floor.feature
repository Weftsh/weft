Feature: A server keeps a floor of free disk
  One app that writes without end must not fill its server's disk and take every other app, build and record on it
  down with it. Each server keeps a tenth of its disk free (`WEFT_DISK_FLOOR` sets how much): under that, it removes
  the builds it no longer runs, then stops the app writing most, keeping its files, and starts nothing new until there
  is room again (decision 0185).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: The app filling the disk is stopped with its files kept, and its visitors and team are told why
    Given the repository acme/shop is an app that writes a file on each visit
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the server's disk is nearly full
    And the server looked at its disk
    When shop.weft.test is visited
    And the server looks at its disk
    Then the router on that server answers "shop.weft.test/" with status 503 and "This app was stopped: it was filling its server's disk."
    And the files shop wrote are still on the server
    When the server next says what its apps are doing
    And I run `weft deployments list shop`
    Then it prints "failed"
    And it prints "its server stopped it: it was writing while the server's disk was nearly full"
    When I run `weft logs shop`
    Then it prints "stopped this app: it was writing files or output while this server's disk is nearly full"

  Scenario: An app that writes nothing is not stopped, however full the disk
    Given the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the server's disk is nearly full
    And the server looked at its disk
    When shop.weft.test is visited
    And the server looks at its disk
    Then the router on that server answers "shop.weft.test/" with "hello at /"

  Scenario: A stopped app stays stopped turn after turn, and a deploy starts it again
    Given the repository acme/shop is an app that writes a file on each visit
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the server's disk is nearly full
    And the server looked at its disk
    And shop.weft.test was visited
    And the server looked at its disk
    When the server takes its next turn
    Then the router on that server answers "shop.weft.test/" with status 503 and "This app was stopped: it was filling its server's disk."
    When the server's disk has room again
    And I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "hello at /"

  Scenario: Nothing new is built while the disk is under its floor
    Given the repository acme/shop is an app that answers "hello"
    And a server is connected
    And the server's disk is nearly full
    And I ran `weft deploy shop`
    When the server takes its next job
    And I run `weft deployments list shop`
    Then it prints "this server's disk is nearly full"

  Scenario: Builds the server no longer runs are removed before any app is stopped
    Given the repository acme/shop is an app that writes a file on each visit
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop`
    And the server took its next job
    And the server has stopped shop's first revision
    And shop's first build was made two hours ago and holds a megabyte
    And the server's disk is nearly full
    And the server looked at its disk
    When shop.weft.test is visited
    And the server looks at its disk
    Then shop's first build is gone from the server
    And the router on that server answers "shop.weft.test/" with "hello at /"
