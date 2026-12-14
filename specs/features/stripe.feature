@stripe
Feature: The hosted plan follows Stripe itself
  billing.feature holds the plan to Stripe's stand-in on every push. This holds it to Stripe: the control plane, an
  agent, its router and the CLI built from this tree, billing through a Stripe account in test mode, its webhook
  sent by Stripe and forwarded by Stripe's own CLI, signed as Stripe signs it, and a person paying at Stripe's own
  checkout page with Stripe's test cards.

  This is run by tools/stripe-test.sh, on demand in the vendors workflow with the maintainer's test mode key
  (decision 0125), not with the other features: Stripe cannot be reached on a push, and no push may spend a key.

  Scenario: A plan follows Stripe's webhook through every standing
    Given Weft billing through Stripe in test mode, its webhook forwarded by Stripe's CLI, and one server
    Then the team has no plan, and may deploy until its first app is live
    When the team's first app is live
    Then a new deploy waits for a card, and the app keeps serving
    When a person pays at Stripe's checkout page with a test card
    Then Stripe's webhook puts the plan on, and a deploy builds
    When two more servers connect
    Then the plan's quantity at Stripe follows the servers, and Stripe prorates the change
    When Stripe bills the plan and the card is declined
    Then Stripe's webhook keeps the plan on while Stripe tries again, and a deploy still builds
    When the card is replaced and the invoice paid
    Then Stripe's webhook says the plan is paid again
    When the plan is cancelled at Stripe
    Then Stripe's webhook lapses the plan, a new deploy waits for a card, and the app keeps serving
    When the person pays at a new checkout link
    Then Stripe's webhook puts the plan on again for the same customer, and a deploy builds
    And a late event of the cancelled subscription leaves the plan on
    And an event signed with another secret is refused
    And the activity log has each change Stripe made, once
    And the plan's portal link opens Stripe's customer portal
