Feature: Hosted abuse controls: a report link, reputation checks on new apps, and takedown
  Free subdomains attract phishing (decision 0089). Anyone can report an app by its address, with no account. The
  operator takes an app down: its names leave Weft's DNS within a minute, its servers stop serving and running it,
  and its team is told why. A name that reads like a brand's sign-in page is refused, and an app Google's Web Risk
  lists is taken down at once, unless the operator looked at it and put it back.

  Background:
    Given the control plane is running with GitHub sign-in, open to sign-up
    And the control plane answers DNS for its domains
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"
    And a server at 95.217.0.10 is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: Anyone can report an app by its address, and the operator sees it
    When someone reports "https://shop.weft.test/login" as phishing, saying "A copy of my bank's sign-in page"
    Then the report is taken
    When I run `weft abuse`
    Then it prints "https://shop.weft.test/login"
    And it prints "phishing"
    And it prints "A copy of my bank's sign-in page"
    And it prints "reported once"

  Scenario: Reports of one app for one reason are counted as one
    When someone reports "https://shop.weft.test/login" as phishing, saying "A copy of my bank's sign-in page"
    And someone reports "https://shop.weft.test/" as phishing, saying "Asks for my card"
    And someone reports "https://main--shop.preview.test/" as phishing, saying "The same page again"
    And I run `weft abuse`
    Then it prints "reported 3 times"
    And it prints "Asks for my card"
    And it prints "The same page again"

  Scenario: An address this control plane does not serve cannot be reported
    When someone reports "https://example.com/login" as phishing, saying "Not ours at all"
    Then the report is refused, saying "That address is not served here"

  Scenario: The operator takes an app down: its name leaves DNS and its server stops serving it
    Given "shop.weft.test" resolves to 95.217.0.10
    When I run `weft abuse takedown shop --reason "Phishing for a bank's customers"`
    Then "shop.weft.test" does not exist
    And the server's routing table has no route for "shop.weft.test"
    When I run `weft projects get shop`
    Then it prints "taken down by this control plane's operator: Phishing for a bank's customers"

  Scenario: Taking an app down closes its reports
    Given someone reported "https://shop.weft.test/login" as phishing, saying "A copy of my bank's sign-in page"
    And I ran `weft abuse takedown shop --reason "Phishing for a bank's customers"`
    When I run `weft abuse`
    Then it does not print "https://shop-1757ems0.weft.test/login"
    And it prints "Phishing for a bank's customers"

  Scenario: A project taken down cannot be deployed
    Given I ran `weft abuse takedown shop --reason "Phishing for a bank's customers"`
    When I run `weft deploy shop`
    Then the command fails with exit code 4
    And it says "shop was taken down by this control plane's operator: Phishing for a bank's customers"

  Scenario: The operator puts a project back, and its name returns
    Given I ran `weft abuse takedown shop --reason "Phishing for a bank's customers"`
    And "shop.weft.test" does not exist
    When I run `weft abuse restore shop`
    Then "shop.weft.test" resolves to 95.217.0.10

  Scenario: Only the operator takes an app down
    Given monalisa ran `weft login` and signed in with GitHub in the browser
    Then `weft abuse takedown shop --reason Phishing` with their saved token fails with exit code 4
    And `weft abuse` with their saved token fails with exit code 4

  Scenario: A name that reads like a brand's sign-in page is refused
    When I run `weft projects create paypal-login --repo acme/shop`
    Then the command fails with exit code 3
    And it says "paypal-login reads like PayPal's sign-in page, which a name here cannot: pick another."
    And I can run `weft projects create paypal-checkout-demo --repo acme/shop`

  Scenario: An app Google's Web Risk lists is taken down at once, and the operator is told
    Given Web Risk lists "https://shop.weft.test/" as social engineering
    When the reputation check runs
    Then "shop.weft.test" does not exist
    When I run `weft projects get shop`
    Then it prints "taken down by this control plane's reputation check: Google's Web Risk lists https://shop.weft.test/ for phishing"
    When I run `weft abuse`
    Then it prints "Google's Web Risk lists https://shop.weft.test/ for phishing"

  Scenario: The check leaves alone an app the operator looked at and put back
    Given Web Risk lists "https://shop.weft.test/" as social engineering
    And the reputation check ran
    And I ran `weft abuse restore shop`
    When 24 hours pass
    And the reputation check runs
    Then "shop.weft.test" resolves to 95.217.0.10
