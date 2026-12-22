@browser
Feature: The dashboard: sending in-app feedback
  A signed-in member has a single Feedback button at desktop and phone widths that opens a dialog, posts to
  `POST /v1/feedback` with only their category, message, and current page path, and reports success or failure cleanly.

  Scenario: A signed-in member sees one Feedback button and can send feedback
    Given octocat is a member of the team
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then I see one Feedback button on desktop and on a phone
    When I open the Feedback dialog and submit a "Feature idea" saying "Add keyboard shortcuts"
    Then the feedback request carried category "idea", message "Add keyboard shortcuts", and page "/"
    And I see "Thanks — your feedback has been sent."

  Scenario: The Feedback dialog takes the keyboard, and gives it back
    Given octocat is a member of the team
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the Feedback dialog by keyboard
    Then the keyboard is in the Feedback dialog
    And closing it with Escape puts the keyboard back on the Feedback button

  Scenario: The Feedback dialog reports when the server cannot accept feedback
    Given octocat is a member of the team
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And the feedback endpoint answers 500
    And I open the Feedback dialog and submit a "Bug report" saying "Deploy button stuck"
    Then I see "Could not send feedback right now. Please try again."

  Scenario: The Feedback dialog reads well for everyone, on a desktop and on a phone
    Given octocat is a member of the team
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the Feedback dialog
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
