Feature: Referrals
  Every member gets a personal referral code and shareable link. A new signup that arrives with that code is
  attributed once; the referrer earns what the referred team's first paid Stripe invoice collected, up to one free
  month, and nothing for an invoice of $0. The card requirement on signup is never waived for a referral (decision 0198).

  Background:
    Given the control plane is running with GitHub sign-in, open to sign-up, billing through Stripe
    And octocat ran `weft login` and signed in with GitHub in the browser

  Scenario: A member gets a stable referral code and link
    When I run `weft referrals` with their saved token
    Then it prints a referral link at weft.sh/r/
    And it prints "0 signed up"
    And it prints "0 paid"
    And it prints "0 free months"
    When I run `weft referrals` with their saved token
    Then it prints the same referral code as before

  Scenario: An invalid referral code on signup is ignored
    Given a new person signs up with referral code "notacode1"
    When I run `weft referrals` with their saved token
    Then it prints "0 signed up"

  Scenario: Signing up with my own referral code does not attribute
    Given I have my referral code
    When I sign up again with that code
    Then I still have 0 signed-up referrals

  Scenario: A referred signup counts, and the first paid invoice credits the referrer once
    Given a new person signs up with my referral code
    When I run `weft referrals` with their saved token
    Then it prints "1 signed up"
    And it prints "0 paid"
    When their first paid invoice clears for $5
    And I run `weft referrals` with their saved token
    Then it prints "1 paid"
    And it prints "1 free months"
    When their first paid invoice clears for $5 again
    And I run `weft referrals` with their saved token
    Then it prints "1 free months"

  Scenario: A $0 invoice does not credit the referrer
    Given a new person signs up with my referral code
    When their first invoice clears for $0
    And I run `weft referrals` with their saved token
    Then it prints "1 signed up"
    And it prints "0 paid"
    And it prints "0 free months"

  # Stripe's word of a payment may never arrive: the control plane also asks by itself.

  Scenario: The referrer is credited though Stripe's event of the payment never arrives
    Given a new person signs up with my referral code
    When they pay $5, and Stripe's event of it does not arrive
    And the control plane asks Stripe who of the referred has paid
    And I run `weft referrals` with their saved token
    Then it prints "1 paid"
    And it prints "1 free months"
    And Stripe holds one credit of $5

  Scenario: The event arrives after the control plane asked by itself
    Given a new person signs up with my referral code
    When they pay $5, and Stripe's event of it does not arrive
    And the control plane asks Stripe who of the referred has paid
    Then Stripe holds one credit of $5
    When their first paid invoice clears for $5
    Then Stripe holds one credit of $5

  Scenario: The event arrived before the control plane asked by itself
    Given a new person signs up with my referral code
    When their first paid invoice clears for $5
    And the control plane asks Stripe who of the referred has paid
    Then Stripe holds one credit of $5

  Scenario: A payment missed long ago is made up for, also when the plan has ended since
    Given a new person signs up with my referral code
    And they paid for the plan two months ago and ended it since, and no event of Stripe's arrived
    When the control plane asks Stripe who of the referred has paid
    And I run `weft referrals` with their saved token
    Then it prints "1 paid"
    And Stripe holds one credit of $5

  Scenario: A $0 invoice the control plane finds by itself does not credit the referrer
    Given a new person signs up with my referral code
    When they pay $0, and Stripe's event of it does not arrive
    And the control plane asks Stripe who of the referred has paid
    And I run `weft referrals` with their saved token
    Then it prints "1 signed up"
    And it prints "0 paid"
    And Stripe holds no credit

  Scenario: Stripe refuses to show one team's invoices, and the next one's referrer is credited
    Given a new person signs up with my referral code
    And they pay $5, and Stripe's event of it does not arrive
    And Stripe refuses to show their invoices
    And another person signs up with my referral code
    And they pay $5, and Stripe's event of it does not arrive
    When the control plane asks Stripe who of the referred has paid
    And I run `weft referrals` with their saved token
    Then it prints "2 signed up"
    And it prints "1 paid"
    And Stripe holds one credit of $5

  Scenario: A control plane that starts again goes on with the referrals it has not asked Stripe about
    Given 10 people sign up with my referral code
    And another person signs up with my referral code
    And they pay $5, and Stripe's event of it does not arrive
    When the control plane asks Stripe who of the referred has paid
    Then Stripe holds no credit
    When the control plane starts again and asks Stripe who of the referred has paid
    And I run `weft referrals` with their saved token
    Then it prints "11 signed up"
    And it prints "1 paid"
    And Stripe holds one credit of $5
