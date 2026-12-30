@browser
Feature: Looking around the demo
  Where the operator turned the demo on (decision 2431), somebody without an account presses "Look around the demo" on
  the sign-in page and walks through the dashboard. Every page says that it is sample data, and "Continue with GitHub" is
  one press away. The demo is nobody's: it takes no session's place, and leaves nothing behind (decision 2439).

  Scenario: The sign-in page leads into the demo, and its main button stays the one it was
    When I open the dashboard
    Then the sign-in page offers the demo, more quietly than "Continue with GitHub"
    When the sign-in picture has come in
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: Nothing on the hosted Weft's sign-in page moves as the demo's link comes
    When it is slow to say that there is a demo at "app.weft.sh", nothing on the sign-in page moves as the link comes

  Scenario: Where the demo is off there is no trace of it
    When I open the sign-in page of a control plane without a demo
    Then it does not offer the demo, and its link into the demo leads to "There is no demo here"

  Scenario: Projects and servers are drawn, and each page says that it is sample data
    When I look around the demo
    Then the page says that it is sample data, with "Continue with GitHub" in reach at desktop and phone widths
    And nothing on it needs a person, and "Continue with GitHub" is its one main button
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I go to "Servers" in the demo
    Then the page says that it is sample data, with "Continue with GitHub" in reach at desktop and phone widths
    And nothing on it needs a person, and "Continue with GitHub" is its one main button
    And the demo refused nothing

  Scenario: What the demo leaves out says what it is for, and asks for nothing
    When I look around the demo
    Then each page the demo leaves out says what it is for:
      | Marketplace | Databases and other services to run on your own servers |
      | Team        | Who is on your team, the tokens your agents use         |
      | Networks    | The projects in one network reach each other            |
    And the demo refused nothing
    And axe finds nothing wrong at desktop and phone widths

  Scenario: The tabs of a project that the demo leaves out say what they are for, and ask for nothing
    When I look around the demo
    And I open its first project
    Then each tab the demo leaves out says what it is for:
      | Variables | What your app reads from its environment |
      | Domains   | Addresses of your own                    |
      | Access    | Who can open the project                 |
      | Settings  | How the project deploys, builds and runs |
    And the demo refused nothing
    And axe finds nothing wrong at desktop and phone widths

  Scenario: A project's deployments, logs and metrics are drawn
    When I look around the demo
    And I open its first project
    And I open its "Logs" tab
    And I open its "Metrics" tab
    Then the page says that it is sample data, with "Continue with GitHub" in reach at desktop and phone widths
    And the demo refused nothing

  Scenario: Whoever is signed in keeps their session when a link leads them into the demo
    Given octocat is a member of the team
    And the team has a project "mine-alone" from "acme/mine-alone"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And somebody sends me the link into the demo
    Then I see "mine-alone"
    And I am still signed in as "octocat"

  Scenario: Signing in from the demo leaves nothing of it, in this tab and the other
    Given octocat is a member of the team
    And the team has a project "mine-alone" from "acme/mine-alone"
    When I look around the demo in two tabs
    And I go on from the demo to GitHub as "octocat"
    Then this tab, and the other as I go on in it, shows "mine-alone" and nothing of the demo

  Scenario: Leaving for the demo leaves nothing of my team, and leaving the demo nothing of it, in both tabs
    Given octocat is a member of the team
    And the team has a project "mine-alone" from "acme/mine-alone"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And another tab has drawn "mine-alone" and waits at the marketplace
    And I sign out
    And I look around the demo
    Then this tab, and the other as I go on in it, shows the demo and nothing of "mine-alone"
    When the other tab waits at the marketplace again
    And I leave the demo
    Then this tab, and the other as I go on in it, shows the sign-in page and nothing of the demo
