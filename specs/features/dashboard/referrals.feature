@browser
Feature: Referrals tab on the team page
  Where the control plane bills, the Team page has a Referrals tab with the person's copyable link and counts
  (decision 0198).

  Scenario: The Referrals tab shows the link and counts at desktop and phone widths
    Given I am signed in on a control plane that bills
    When I open the team's Referrals tab
    Then I see my referral link starting with "https://weft.sh/r/"
    And I see "Signed up", "Paid" and "Free months earned"
    And the referrals heading reads at 1280px and at 375px
    And axe finds nothing wrong at desktop and phone widths

  Scenario: Copying the referral link posts the analytics beacon
    Given I am signed in on a control plane that bills
    And the referrals copied endpoint answers
    When I open the team's Referrals tab
    And I copy my referral link
    Then the referrals copied request was sent
