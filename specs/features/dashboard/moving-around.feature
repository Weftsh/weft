@browser
Feature: The dashboard: moving between its pages
  A member moves between the projects, a project's tabs, the servers and the team without the page loading again,
  and a page they have seen shows what it showed at once, then catches up with what changed (decision 0042, "Fast
  by construction"). That holds after a reload and in a new tab too, for as long as they stay signed in, and for nobody
  else at that browser (decision 0263).

  Scenario: From the projects to a project and through its tabs, the page never loads again
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop" from the list
    And I open its "Variables" tab
    And I open its "Domains" tab
    And I go back to the projects
    Then the page never loaded again
    And the browser's back button shows the domains of "shop"

  Scenario: A page seen before shows at once, then catches up with what changed
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    And the page's timers run as the scenario says
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop" from the list
    And the team gets a project "blog" from "acme/blog" while the API is slow to answer
    # Back within a second of the last answer being asked for, the page takes that one as it is.
    And 2 seconds pass
    And I go back to the projects
    Then I see the project "shop" before the API has answered
    And then I see the project "blog"

  Scenario: Back on a page I saw hours ago, I am told how old it is while its answer is slow to come
    Given octocat is a member of the team
    And a server "srv_hours" with 256 MB has called in
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Then the page lists the server "srv_hours"
    When I go to the marketplace, and 3 hours pass
    Given the "servers list" is slow to come
    When I go back to the servers
    Then the page lists the server "srv_hours"
    When the page asks for the "servers list"
    And 2 seconds pass
    Then I am told that the page is as it was "3 hours ago", and nothing on it has moved
    And on a phone, that line is one line, also with "59 minutes ago" and "11 hours ago"
    And axe finds nothing wrong at desktop and phone widths
    When the "servers list" comes
    Then I am not told that the page is as it was, and nothing on it has moved

  Scenario: Back on a page I saw seconds ago, I am not told how old it is
    Given octocat is a member of the team
    And a server "srv_seconds" with 256 MB has called in
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Then the page lists the server "srv_seconds"
    When I go to the marketplace, and 10 seconds pass
    Given the "servers list" is slow to come
    When I go back to the servers
    Then the page lists the server "srv_seconds"
    When the page asks for the "servers list"
    And 2 seconds pass
    Then I am not told that the page is as it was, and nothing on it has moved

  Scenario: Once all that was old on a page has come, I am not told of an answer from seconds ago
    Given octocat is a member of the team
    And a server "srv_mixed" with 256 MB has called in
    And the page's timers run as the scenario says
    When I open the servers signed in as "octocat"
    Then the page lists the server "srv_mixed"
    When I go to the marketplace, and 3 hours pass
    # The projects read the servers anew, and not the cloud accounts.
    And I go to the projects, and 20 seconds pass
    Given the "servers list" is slow to come
    And the "cloud accounts" are slow to come
    When I go back to the servers
    Then the page lists the server "srv_mixed"
    When the page asks for the "servers list"
    And the page asks for the "cloud accounts"
    And 2 seconds pass
    Then I am told that the page is as it was "3 hours ago", and nothing on it has moved
    When the "cloud accounts" come
    Then I am not told that the page is as it was, and nothing on it has moved

  Scenario: On to a tab I saw seconds ago, I am no longer told of the one from hours ago
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    And the page's timers run as the scenario says
    When I open the project "shop" signed in as "octocat"
    And I open its "Domains" tab
    And I go to the projects, and 3 hours pass
    And I open the project "shop" from the list
    And I open its variables, and 5 seconds pass once they have come
    Given the "domains list" is slow to come
    And the "variables list" is slow to come
    When I open its "Domains" tab
    And the page asks for the "domains list"
    And 2 seconds pass
    Then I am told that the page is as it was "3 hours ago"
    When I open its "Variables" tab
    And the page asks for the "variables list"
    And 2 seconds pass
    Then I am not told that the page is as it was

  Scenario: On a page I open for the first time, I am not told how old another page's answer is
    Given octocat is a member of the team
    And the page's timers run as the scenario says
    When I open the dashboard signed in as "octocat"
    # The marketplace reads the projects too, for a choice it only shows with a service.
    And I go to the servers, and 3 hours pass
    Given the "projects list" is slow to come
    And the "marketplace catalog" is slow to come
    When I go to the marketplace, whose catalog is still coming
    And the page asks for the "projects list"
    And 2 seconds pass
    Then I am not told that the page is as it was

  Scenario: Moved to another team, I am not shown the first one's projects
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop" from the list
    And the control plane next says I am on another team, whose projects are slow to come
    And I go back to the projects
    Then I am not shown the project "shop" once I am on the other team

  Scenario: A link opened in a new tab is still a link
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop" from the list in a new tab
    Then the new tab shows the deployments of "shop"
    And this tab still shows the projects

  Scenario: Where what keeps the answers cannot be loaded, nothing is kept and nobody is told
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    And the code that keeps the answers cannot be loaded
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I open the project "shop" from the list
    Then nothing of the team is left in the browser's storage
    And the page says nothing went wrong
    And nobody is told of code that is still on its way as I leave

  Scenario: No secret is ever in the browser's storage, and what is left out is not drawn until it comes
    Given octocat is a member of the team
    And the team has a project "shop" with a variable, a token, a bucket and a server that is not installed yet
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I visit every page
    Then none of them left a secret in the browser's storage
    When the API is slow to answer
    Then the servers, reloaded, show that server without its key and its install, and the bucket without its key's id
    When the API answers
    Then the servers show how to install that server, and the id of the bucket's key

  # With the pages above in one scenario they took half of its time, and longer with each tab added (#1127).
  Scenario Outline: No secret is in the browser's storage once I have seen <pages>
    Given octocat is a member of the team
    And the team has a project "shop" with a variable, a token, a bucket and a server that is not installed yet
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I visit <pages>
    Then none of them left a secret in the browser's storage

    Examples:
      | pages                |
      | every tab of "shop"  |
      | every tab of my team |

  Rule: What I have seen is there at once after a reload and in a new tab

    Background:
      Given octocat is a member of the team
      And the team has a project "shop" from "acme/shop"
      And a server "srv_seen" with 128 MB has called in
      When I open the dashboard
      And I sign in with GitHub as "octocat"
      And I have seen the servers, the project "shop" and the projects

    Scenario: The projects, the servers and a project's page are there before the API has answered
      Then what the browser keeps is under the team that the API named
      When the API is slow to answer, and the team gets a project "blog"
      Then the projects show "shop" after a reload and in a new tab, before the API has answered
      And the servers show "srv_seen" after a reload and in a new tab, before the API has answered
      And the page of "shop" shows "acme/shop" after a reload and in a new tab, before the API has answered
      When I open the projects again
      And the API answers
      Then then I see the project "blog"

    Scenario: Signing out leaves nothing of the team in the browser
      When I sign out
      Then I am asked to sign in
      And nothing of the team is left in the browser's storage

    Scenario: What a second tab keeps just after I signed out is gone once a page is opened
      When a second tab waits for its answers as I sign out, and keeps one just after that
      And I open the dashboard
      Then nothing of the team is left in the browser's storage

    Scenario: Another person who signs in on the same browser never sees what I saw
      Given "hubot" is a member of the team
      When the API is slow to answer
      And "hubot" signs in on the same browser
      Then nothing drawn since names "shop"
      And nothing of the team is left in the browser's storage

    Scenario Outline: Drawn after a reload, the projects go at once when the first answer says I am on <team>
      When the API is slow to answer
      Then the projects show "shop" after a reload, before the API has answered
      When the first answer to come says that I am on <team>
      Then the project "shop" goes at once
      And nothing of the team is left in the browser's storage

      Examples:
        | team         |
        | another team |
        | no team      |

    Scenario: A session that ended elsewhere takes down what is drawn, and shows the sign-in page
      When the API is slow to answer
      And my session ends elsewhere
      Then the projects show "shop" after a reload, before the API has answered
      When the API answers
      Then I am asked to sign in
      And nothing of the team is left in the browser's storage

    Scenario: Autoscaling changed elsewhere since is what its choice says, once the API has answered
      Given the team has a Hetzner account in "nbg1"
      And I have seen the servers, with autoscaling in hetzner "Off"
      When the API is slow to answer
      And autoscaling in hetzner is set to "dry-run" elsewhere
      Then autoscaling in hetzner shows "Off" after a reload, before the API has answered
      When the API answers
      Then autoscaling in hetzner shows "Dry run"

    Scenario: What a server takes, changed elsewhere since, is changed from how it is now
      When the API is slow to answer
      And "srv_seen" is set to take "preview" elsewhere
      Then what "srv_seen" takes, opened after a reload, is not there to change before the API has answered
      When the API answers
      Then what "srv_seen" takes is there to change, with only "Previews" chosen

    Scenario: A project's setting, changed elsewhere since, is changed from how it is now
      Given I have seen the settings of "shop"
      When the API is slow to answer
      And the production branch of "shop" is set to "release" elsewhere
      Then the production branch of "shop", opened after a reload, is not there to change before the API has answered
      When the API answers
      Then the production branch is there to change, from "release"

    Scenario: Where a variable applies, changed elsewhere since, is changed from how it is now
      Given I have seen the variables of "shop", API_KEY among them
      When the API is slow to answer
      And API_KEY of "shop" is set to apply only in production elsewhere
      Then API_KEY of "shop", opened after a reload, is not there to change before the API has answered
      When the API answers
      Then API_KEY is there to change, applying only in production

    Scenario: The size of a cloud account's servers, changed elsewhere since, is changed from how it is now
      Given the team has a Hetzner account in "nbg1"
      And I have seen the servers, with autoscaling in hetzner "Off"
      When the API is slow to answer
      And the server size in hetzner is set to "cx42" elsewhere
      Then the server size in hetzner, opened after a reload, is not there to change before the API has answered
      When the API answers
      Then the server size in hetzner is there to change, from "cx42"

    Scenario: A cloud account's limit, raised elsewhere since, is not lowered by the click that raises it
      Given the team has a Hetzner account in "nbg1" with a server in it
      And I have seen the servers, with autoscaling in hetzner "Off"
      When the API is slow to answer
      And hetzner is let run up to 6 servers elsewhere
      Then "Raise to 4" in hetzner's account, after a reload, cannot be pressed before the API has answered
      When the API answers
      Then hetzner's account no longer says "Raise to 4"
      And the API lists hetzner in "nbg1" with up to 6 servers

    Scenario: A browser that signed in before there were marks shows what comes and keeps nothing
      When the browser has no mark of its sign-in
      And I have seen the servers, the project "shop" and the projects again
      Then nothing of the team is left in the browser's storage
