Feature: Hosted billing: $5 a month with two servers, $3 for each after
  On the hosted control plane a team pays $5 a month with two servers included and $3 a month for each server
  after, prorated by Stripe whenever its count of connected servers changes. No card is asked for until the team's
  first app is live; then new builds and a third server need the plan, while everything the team already has keeps
  running. A self-hosted control plane never charges or asks (decision 0087).

  Scenario: A self-hosted control plane never asks for a card
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And a deploy of main whose build succeeded
    When I run `weft deploy shop`
    Then the command succeeds
    And `weft billing` says "this control plane does not bill"

  Scenario: No card until the first app is live
    Given the control plane bills through Stripe
    And I ran `weft projects create shop --repo acme/shop`
    When I run `weft deploy shop`
    Then the command succeeds
    And `weft billing` says "no plan yet: free until your first app is live"

  Scenario: Once the first app is live, a new build asks for a card and the app keeps serving
    Given the control plane bills through Stripe
    And I ran `weft projects create shop --repo acme/shop`
    And a deploy of main whose build succeeded
    When I run `weft deploy shop --branch feature/login`
    Then the command fails with exit code 8
    And it says "Your first app is live. Add a card to keep deploying: $5 a month with 2 servers (weft billing checkout)"
    And production serves the first deployment

  Scenario: A deploy made before the first app is live, and built after it is, waits for a card
    Given the control plane bills through Stripe
    And I ran `weft projects create shop --repo acme/shop`
    And I ran `weft deploy shop`
    And I ran `weft deploy shop --branch feature/login`
    When a server builds the deploys it is given
    Then production serves the first deployment
    And `weft deployments list shop` shows the latest deployment as "failed"
    And `weft deployments list shop` says "Your first app is live. Add a card to keep deploying: $5 a month with 2 servers (weft billing checkout)"
    And `weft activity` says once "held back a deploy of feature/login of shop"

  Scenario: A third server needs the plan
    Given the control plane bills through Stripe
    And 2 servers are connected
    When I run `weft servers connect 203.0.113.9`
    Then the command fails with exit code 8
    And it says "A third server needs a plan: $5 a month with 2 servers, $3 for each after (weft billing checkout)"

  Scenario: Paying at the checkout link puts the plan on
    Given the control plane bills through Stripe
    And I ran `weft projects create shop --repo acme/shop`
    And a deploy of main whose build succeeded
    When I run `weft billing checkout`
    Then it prints a Stripe Checkout link
    When the person pays at that link
    Then `weft billing` says "on: 1 server, $5.00 a month"
    And I can run `weft deploy shop --branch feature/login`
    And `weft activity` says once "plan on: 1 server, $5.00 a month"

  Scenario: Asking twice gives the same link
    Given the control plane bills through Stripe
    And I ran `weft billing checkout`
    When I run `weft billing checkout`
    Then it prints the same Stripe Checkout link
    And Stripe holds one checkout session for the team

  Scenario: A promotion code given at the terminal starts the plan with it
    Given the control plane bills through Stripe
    And I ran `weft billing checkout`
    When I run `weft billing checkout --promo-code FIRSTMONTH`
    Then it prints a Stripe Checkout link
    And that checkout takes the promotion code "FIRSTMONTH"
    And the link given before it can no longer be paid at

  Scenario: The activity log names the price a promotion code leaves
    Given the control plane bills through Stripe
    And 1 server is connected
    And I ran `weft billing checkout --promo-code TWOOFF`
    When the person pays at that link
    Then `weft billing` says "on: 1 server, $3.00 a month ($2.00 off forever)"
    And `weft activity` says once "plan on: 1 server, $3.00 a month ($2.00 off forever)"

  Scenario: A mistyped promotion code is refused, and the link given before still works
    Given the control plane bills through Stripe
    And I ran `weft billing checkout`
    When I run `weft billing checkout --promo-code INVALID`
    Then the command fails with exit code 3
    And it says "Promotion code not found or inactive"
    And Stripe holds one checkout session for the team

  Scenario: A team on a plan is not given another
    Given the control plane bills through Stripe
    And the team is on a plan
    When I run `weft billing checkout`
    Then the command fails with exit code 6
    And it says "Already on a plan: weft billing portal"

  Scenario: The quantity follows the servers, and Stripe prorates the rest
    Given the control plane bills through Stripe
    And the team is on a plan
    And 1 server is connected
    When 2 more servers are connected
    And half a minute passes
    Then Stripe's subscription for the team has a quantity of 3
    And `weft billing` says "on: 3 servers, $8.00 a month"

  Scenario: A lapsed plan refuses new builds and keeps every app serving
    Given the control plane bills through Stripe
    And the team is on a plan
    And I ran `weft projects create shop --repo acme/shop`
    And a deploy of main whose build succeeded
    When Stripe cancels the team's subscription
    Then `weft billing` says "lapsed: new deploys and servers wait for a card (weft billing checkout)"
    And `weft deploy shop` fails with exit code 8
    And production serves the first deployment

  Scenario: A declined card keeps the plan on while Stripe tries again
    Given the control plane bills through Stripe
    And the team is on a plan
    And I ran `weft projects create shop --repo acme/shop`
    When Stripe marks the team's subscription past due
    Then `weft billing` says "on, but the last payment failed: Stripe is trying again"
    And I can run `weft deploy shop`

  Scenario: A late event never puts back an older standing
    Given the control plane bills through Stripe
    And the team is on a plan
    When Stripe sends the "past_due" event from before the plan was paid
    Then the control plane answers it 200
    And `weft billing` says "on: 1 server, $5.00 a month"

  Scenario: Stripe is answered while the team's plan is being changed, and its word counts once that is done
    Given the control plane bills through Stripe
    And the team is on a plan
    And another change to the team's plan is under way
    When Stripe cancels the team's subscription
    Then the control plane answers it 200
    When that change is done
    Then `weft activity` says once "plan lapsed: new deploys and servers wait for a card"
    And `weft billing` says "lapsed: new deploys and servers wait for a card (weft billing checkout)"

  Scenario: An event signed with another secret is refused
    Given the control plane bills through Stripe
    When an event arrives signed with another secret
    Then the control plane answers it 400
    And `weft billing` says "no plan yet: free until your first app is live"

  Scenario: Cards and invoices are managed at Stripe
    Given the control plane bills through Stripe
    And the team is on a plan
    When I run `weft billing portal`
    Then it prints a Stripe billing portal link

  Scenario: An agent cannot reach billing
    Given the control plane bills through Stripe
    And I ran `weft projects create shop --repo acme/shop`
    And I made an agent token "release" with `weft tokens create --name release --project shop --reach production`
    When the agent runs `weft billing checkout`
    Then the command fails with exit code 4
    And it says "a person's token"


  Scenario: A subscription discounted at Stripe says what a month costs after the discount
    Given the control plane bills through Stripe
    And the team is on a plan
    And 1 server is connected
    When 2 more servers are connected
    And half a minute passes
    Then `weft billing` says "on: 3 servers, $8.00 a month"
    When Stripe discounts the team's subscription by 80% off forever
    Then `weft billing` says "on: 3 servers, $1.60 a month (80% off forever)"
    When Stripe discounts the team's subscription by 100% off forever
    Then `weft billing` says "on: 3 servers, $0.00 a month (100% off forever)"
    When Stripe discounts the team's subscription by $9.00 off forever
    Then `weft billing` says "on: 3 servers, $0.00 a month ($9.00 off forever)"
    When Stripe removes the discount from the team's subscription
    Then `weft billing` says "on: 3 servers, $8.00 a month"

  # `{webhook}` is the control plane's own address with /v1/webhooks/stripe, and `{all}` every event Weft acts on.
  Scenario Outline: The log says what stands at Weft's address at Stripe, and what to set there
    Given the control plane bills through Stripe
    And Stripe <stripe>
    When the control plane checks which events Stripe sends
    Then its log says of Stripe "<line>"
    And Stripe was asked to change no endpoint
    And I can run `weft billing checkout`

    Examples:
      | stripe                                                                                        | line |
      | has an enabled endpoint at {webhook} sending all                                              | Stripe's webhook endpoint at {webhook} sends every event Weft acts on: {all} |
      | has an enabled endpoint at {webhook} sending *                                                | Stripe's webhook endpoint at {webhook} sends every event Weft acts on: {all} |
      | has no endpoint                                                                               | Stripe has no webhook endpoint at {webhook}, so Stripe tells Weft nothing: make one there in Stripe's Dashboard that sends {all}, and give Weft its signing secret (WEFT_STRIPE_WEBHOOK_SECRET) |
      | has an enabled endpoint at https://other.example/hook sending *                               | Stripe has no webhook endpoint at {webhook}, so Stripe tells Weft nothing: make one there in Stripe's Dashboard that sends {all}, and give Weft its signing secret (WEFT_STRIPE_WEBHOOK_SECRET) |
      | has a disabled endpoint at {webhook} sending *                                                | Stripe's webhook endpoint at {webhook} is disabled, so Stripe tells Weft nothing: enable it in Stripe's Dashboard, and have it send {all} |
      | has 2 enabled endpoints at {webhook}                                                          | Stripe has 2 enabled webhook endpoints at {webhook}: keep the one whose signing secret Weft was given (WEFT_STRIPE_WEBHOOK_SECRET), and delete the rest in Stripe's Dashboard |
      | lets the key read no endpoint                                                                 | could not check which events Stripe sends, and tries again in a day: the key in WEFT_STRIPE_SECRET_KEY may not read webhook endpoints. Give it 'Webhook Endpoints, Event Destinations: Read' in Stripe's Dashboard |
      | does not answer for its endpoints                                                             | could not check which events Stripe sends, and tries again in a day: Stripe could not be reached |

  Scenario Outline: An event Stripe does not send Weft is added, and every other stays
    Given the control plane bills through Stripe
    And Stripe has an enabled endpoint at https://other.example/hook sending charge.failed
    And Stripe has an enabled endpoint at {webhook} sending <before>
    When the control plane checks which events Stripe sends
    Then its log says of Stripe "Stripe's webhook endpoint at {webhook} did not send <missing>, which Weft acts on: Weft added what was missing"
    And Stripe's endpoint at {webhook} sends <after>
    And Stripe's endpoint at https://other.example/hook sends charge.failed
    When the control plane checks which events Stripe sends
    Then its log says of Stripe "Stripe's webhook endpoint at {webhook} sends every event Weft acts on: {all}"
    And Stripe was asked once to change an endpoint

    Examples:
      | before                                                   | missing                                  | after                                   |
      | all but invoice.paid                                     | invoice.paid                             | all                                     |
      | all but checkout.session.completed, invoice.paid         | checkout.session.completed, invoice.paid | all                                     |
      | all but invoice.paid and also charge.failed, payout.paid | invoice.paid                             | all and also charge.failed, payout.paid |

  Scenario: A key that may read and not write leaves the missing event to be added by hand
    Given the control plane bills through Stripe
    And Stripe has an enabled endpoint at {webhook} sending all but invoice.paid
    And Stripe lets the key change no endpoint
    When the control plane checks which events Stripe sends
    Then its log says of Stripe "Stripe's webhook endpoint at {webhook} does not send invoice.paid, which Weft acts on, and the key in WEFT_STRIPE_SECRET_KEY may not add what is missing: add it in Stripe's Dashboard, or give the key 'Webhook Endpoints, Event Destinations: Write' there and Weft adds it"
    And Stripe's endpoint at {webhook} sends all but invoice.paid
    And I can run `weft billing checkout`

  Scenario: Stripe stops answering before it said whether the missing event was added
    Given the control plane bills through Stripe
    And Stripe has an enabled endpoint at {webhook} sending all but invoice.paid
    And Stripe stops answering once it listed its endpoints
    When the control plane checks which events Stripe sends
    Then its log says of Stripe "Stripe's webhook endpoint at {webhook} did not send invoice.paid, which Weft acts on. Stripe could not be reached as Weft added what was missing, so it is not known whether it was added: Weft looks again in ten minutes"
    When Stripe answers again
    And the control plane checks which events Stripe sends
    Then its log says of Stripe "Stripe's webhook endpoint at {webhook} did not send invoice.paid, which Weft acts on: Weft added what was missing"
    And Stripe's endpoint at {webhook} sends all
