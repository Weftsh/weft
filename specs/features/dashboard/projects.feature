@browser
Feature: The dashboard: signing in and projects
  A member drives their team's projects from a browser (decision 0042). The control plane serves the dashboard
  and it signs in with GitHub; everything it does, the CLI and MCP do too. These run in Chromium through
  Playwright against the real control plane; the Rust runner leaves them alone.

  Scenario: Someone not signed in is asked to continue with GitHub
    When I open the dashboard
    Then I see "Continue with GitHub"
    And I see "Your app, live on your own servers"
    And I see "First deploy in about 5 minutes"
    And I see "Already use Weft?"
    And I see "acme/web-app → a URL of its own"

  Scenario: A member signs in and sees their team's projects
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then I see the project "shop"
    And I see "octocat"

  Scenario: Each project says at a glance whether it is up, and what is under way since
    Given octocat is a member of the team
    And the team has a project "up-live" from "acme/up-live"
    And "up-live" has two ready deployments of "main"
    And "up-live" is building "feature/login"
    And the team has a project "up-new" from "acme/up-new"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the project "up-live" says "Live"
    And the project "up-live" says "Building feature/login"
    And the project "up-new" says "Not deployed yet"
    When a server builds every waiting deployment
    Then the project "up-live" no longer says "Building feature/login"

  Scenario: A build under way is shown as done after a read was refused, without loading the page again
    Given octocat is a member of the team
    And the team has a project "up-again" from "acme/up-again"
    And "up-again" has two ready deployments of "main"
    And "up-again" is building "feature/again"
    And the page's timers run as the scenario says
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the project "up-again" says "Building feature/again"
    Given the "projects list" is slow to come
    When 4 seconds pass
    And the "projects list" is refused, saying "the database did not answer"
    Then "the database did not answer" is on the page once
    And I am told "This list is" old
    And the project "up-again" says "Building feature/again"
    When a server builds every waiting deployment
    And 4 seconds pass
    And the "projects list" comes
    Then the project "up-again" no longer says "Building feature/again"
    And I am not told "This list is" old
    And I do not see "the database did not answer"
    And the page never had two of the "projects list" on their way

  Scenario: A project read between its build and production moving is shown as live, without loading the page again
    Given octocat is a member of the team
    And the team has a project "up-soon" from "acme/up-soon"
    And "up-soon" is building "main"
    And "up-soon" is read as ready before production has moved
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the project "up-soon" says "Waiting for a server"
    When a server builds every waiting deployment
    Then the project "up-soon" says "Not in production yet"
    When production has moved
    Then the project "up-soon" says "Live"

  Scenario: A list of projects refused at first is asked for again, and shown when it comes
    Given octocat is a member of the team
    And the team has a project "up-late" from "acme/up-late"
    And the page's timers run as the scenario says
    And the "projects list" is slow to come
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And the "projects list" is refused, saying "the database did not answer"
    Then "the database did not answer" is on the page once
    When 4 seconds pass
    And the "projects list" comes
    Then I see the project "up-late"
    And I do not see "the database did not answer"

  Scenario: A long branch that failed is read whole in the list
    Given octocat is a member of the team
    And the team has a project "long-branch" from "acme/long-branch"
    And "long-branch" has two ready deployments of "main"
    And the newest deployment of "long-branch", of the branch "fix_update_express_and_all_of_its_middleware_packages_to_latest_major", failed
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then all of "fix_update_express_and_all_of_its_middleware_packages_to_latest_major failed" can be read at desktop and phone widths

  Scenario: A project taken down says so and why, in the list and on its page, and offers no dead address or deploy
    Given octocat is a member of the team
    And the team has a project "down-shop" from "acme/down-shop"
    And "down-shop" has two ready deployments of "main"
    And the operator took "down-shop" down for "Phishing for a bank's customers"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the project "down-shop" says "Taken down"
    And the project "down-shop" says "Phishing for a bank's customers"
    And the project "down-shop" links to no address
    When I open the project "down-shop" from the list
    Then I see "down-shop was taken down by this control plane's operator: Phishing for a bank's customers."
    And the newest deployment shows no address
    And nothing offers to deploy it
    And axe finds nothing wrong at desktop and phone widths

  Scenario: A project its team stopped says so in the list, by whom and since when, and offers no address
    Given octocat is a member of the team
    And the team has a project "off-shop" from "acme/off-shop"
    And "off-shop" has two ready deployments of "main"
    And "off-shop" is stopped
    And the team has a project "off-new" from "acme/off-new"
    And "off-new" is stopped
    And the team has a project "off-down" from "acme/off-down"
    And "off-down" is stopped
    And the operator took "off-down" down for "phishing"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the project "off-shop" says "Stopping · by "
    And the project "off-shop" links to no address
    And the project "off-new" says "Stopping"
    And the project "off-new" does not show "Not deployed yet"
    And the project "off-down" says "Taken down"
    And the project "off-down" does not show "Stopp"
    When the server says that nothing of "off-shop" runs on it
    Then the project "off-shop" says "Stopped · by "
    And the project "off-shop" says "just now"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A private project shows the address its networks reach as words, not a link, and says it can have no domain
    Given octocat is a member of the team
    And the team has a project "inner" from "acme/inner"
    And "inner" has two ready deployments of "main"
    And "inner" is private
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the project "inner" says "http://inner.internal"
    And the project "inner" links to no address
    When I open the project "inner" from the list
    Then the page shows "http://inner.internal" marked "Private", and links to no address
    And the newest deployment shows "http://inner.internal" as words, and no link
    When I open its "Domains" tab
    Then I see "inner is private: it has no public address, so it can have no domain."
    And nothing offers to add a domain
    And axe finds nothing wrong at desktop and phone widths

  Scenario: Someone on no team is told how to join one
    When I open the dashboard
    And I sign in with GitHub as "monalisa"
    Then I see "weft members add"

  Scenario: A member makes a project from a repository, and it deploys at once
    Given octocat is a member of the team
    And a server is connected
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I make a project "journal" from "acme/journal"
    Then I am on the project "journal"
    And the newest deployment is of "main" and "building"
    And the API lists the project "journal"

  Scenario: A member installs Weft's GitHub App from the form, and the form offers its repositories
    Given octocat is a member of the team
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I install Weft's GitHub App on octocat's own repository "notes" from the new project form
    Then the new project form offers "octocat/notes"
    And axe finds nothing wrong at desktop and phone widths
    When I make a project "notes" from "octocat/notes"
    Then I am on the project "notes"

  Scenario: A project name that cannot be an address is refused, and says why
    Given octocat is a member of the team
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I make a project "Not A Name" from "acme/blog"
    Then I see "lowercase letters, digits and single hyphens only"
    And the API does not list the project "Not A Name"

  Scenario: Signing out ends the session
    Given octocat is a member of the team
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I sign out
    Then I see "Continue with GitHub"

  Scenario: The projects page reads well for everyone, on a desktop and on a phone
    Given octocat is a member of the team
    And the team has a project "shop" from "acme/shop"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A project with a verified custom domain shows that domain, not its platform name, in the list and on its page
    Given octocat is a member of the team
    And the team has a project "domshop" from "acme/domshop"
    And "domshop" has two ready deployments of "main"
    And DNS answers "domshop.example" with production's address
    And the team has a project "domshop" with the domain "domshop.example"
    And the team has a project "domshop" with the domain "waiting.domshop.com"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then the project "domshop" links to "https://domshop.example" showing "domshop.example"
    And the project "domshop" does not show "weft.localhost"
    And the API shows "domshop" at "https://domshop.example"
    When I open the project "domshop" from the list
    Then the project header links to "https://domshop.example" showing "domshop.example"
    And the production deployment links to "https://domshop.example" showing "domshop.example"
    And the project page does not show "weft.localhost"
    And the custom domain links fit desktop and phone widths
