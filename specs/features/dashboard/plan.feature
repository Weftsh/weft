@browser
Feature: The dashboard: the team's plan
  On a control plane that bills (decision 0087), the Team page has a Plan tab that says what `weft billing` says:
  where the team's plan stands, the servers it counts and when it renews, and the one thing to do next at Stripe: add
  a card while the plan is off, or manage it in Stripe's portal while it is on. A control plane that does not bill,
  as every self-hosted one, has no Plan tab. A server that waits for the plan says so where it was refused, with the
  way to the Plan tab beside it.

  Scenario: A control plane that does not bill has no Plan tab
    Given octocat is a member of the team
    When I open the team's members signed in as "octocat"
    Then the team's tabs are "Members, Tokens, Alerts, Webhooks, Activity, Storage"

  Scenario: Paying at Stripe puts the plan on as soon as the person is back, before Stripe's own word arrives
    When I open the plan where the control plane bills, signed in as "plan-payer"
    Then I see "No plan yet: free until your first app is live"
    And I see "$5 a month with 2 servers, $3 for each after, prorated by Stripe."
    When I add a card and pay at Stripe
    Then I see "On: 1 server, $5.00 a month"
    And I see "0 servers connected · renews"
    And the plan offers "Manage at Stripe"
    And the team's activity says Stripe put the plan on, once
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A plan cancelled in Stripe's portal lapses and says what waits, and a card puts it back on
    Given "plan-lapses" is on a plan where the control plane bills
    When I cancel the plan in Stripe's portal
    Then I see "Lapsed: new deploys and servers wait for a card"
    When I add a card and pay at Stripe
    Then I see "On: 1 server, $5.00 a month"

  Scenario: A third server waits for the plan, and the way to the Plan tab is beside the refusal
    When I open the servers where the control plane bills, signed in as "plan-third"
    And I connect the server "203.0.113.31" as "root" on port "22"
    And the "Connect a server" form closes, saying "Add Weft's key to it, then install Weft, from its row below."
    And I connect the server "203.0.113.32" as "root" on port "22"
    And the "Connect a server" form closes, saying "Add Weft's key to it, then install Weft, from its row below."
    And I connect the server "203.0.113.33" as "root" on port "22"
    Then I see "A third server needs a plan: $5 a month with 2 servers, $3 for each after"
    When I follow "Add a card" beside it
    Then the Plan tab is open, saying "No plan yet: free until your first app is live"

  Scenario: The plan, before any card, reads at desktop and phone widths
    When I open the plan where the control plane bills, signed in as "plan-looks"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A 100% off forever promo code skips collecting a card, while a temporary promo still requires one
    When I open the plan where the control plane bills, signed in as "plan-promo"
    And I start checkout with promo code "NOPE"
    Then I see "Promotion code not found or inactive"
    When I start checkout with promo code "FIRSTMONTH"
    Then Stripe asks for a card at checkout
    When I go back to Weft from Stripe
    And I start checkout with promo code "ADMINREMIX"
    Then Stripe skips asking for a card at checkout
    When I finish checkout at Stripe
    Then I see "On: 1 server, $0.00 a month (100% off forever)"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A plan checked out with EARLY25 shows what a month costs after 80% off, at desktop and phone widths
    When I open the plan where the control plane bills, signed in as "plan-early25"
    And I start checkout with promo code "EARLY25"
    Then Stripe asks for a card at checkout
    When I finish checkout at Stripe
    Then I see "On: 1 server, $1.00 a month (80% off forever)"
    And the plan heading reads "On: 1 server, $1.00 a month (80% off forever)" at 1280px and at 375px
    And I do not see "$5.00 a month"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A coupon applied or removed in Stripe's portal shows on the plan without waiting for a webhook
    Given "plan-coupon" is on a plan where the control plane bills
    When I apply the promotion code "EARLY25" in Stripe's portal
    Then I see "On: 1 server, $1.00 a month (80% off forever)"
    And the plan heading reads "On: 1 server, $1.00 a month (80% off forever)" at 1280px and at 375px
    When I apply the promotion code "ADMINREMIX" in Stripe's portal
    Then I see "On: 1 server, $0.00 a month (100% off forever)"
    And the plan heading reads "On: 1 server, $0.00 a month (100% off forever)" at 1280px and at 375px
    When I apply the promotion code "TWOOFF" in Stripe's portal
    Then I see "On: 1 server, $3.00 a month ($2.00 off forever)"
    And the plan heading reads "On: 1 server, $3.00 a month ($2.00 off forever)" at 1280px and at 375px
    When I remove the discount in Stripe's portal
    Then I see "On: 1 server, $5.00 a month"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
