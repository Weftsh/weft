@browser
Feature: The dashboard: new-user onboarding
  A brand-new team is guided from sign-in through a first server, repository and deploy to a live URL, without a
  cold empty project form. The checklist follows real server and project state; Skip for now is remembered. The
  repository picker prefills the project name and a future host preview. The first deploy opens build output, and
  a live URL offers Copy and Open. Holds at 375px and 1280px in light and dark with no sideways scroll.

  Scenario: The sign-in screen states the promise and shows a first-deploy preview
    When I open the dashboard
    Then I see "Continue with GitHub"
    And I see "Already use Weft?"
    And I see "Sign in"
    And I see "Your app, live on your own servers"
    And I see "First deploy in about 5 minutes"
    And I see "acme/web-app → a URL of its own"
    And I see "at a URL of its own"
    And I see "Your app answers on your own servers, at an address Weft gives it or at a domain of yours."
    And the sign-in screen fits without sideways scroll at 375 and 1280 in light and dark

  Scenario: The sign-in screen's picture ends under its last line at every width
    When I open the dashboard
    Then the sign-in picture ends right under its last line at 320, 375, 768 and 1280

  Scenario: The sign-in screen works without its picture when the picture's code does not load
    Given the code of the sign-in picture does not load
    When I open the dashboard
    Then I see "Your app, live on your own servers"
    And I see "Continue with GitHub"
    And the sign-in screen says nothing of its missing picture

  Scenario: Nothing on the sign-in screen moves when its picture comes late
    When the code of the sign-in picture comes late, nothing on the sign-in screen moves at 320, 375 and 1280

  Scenario: The hosted Weft says at sign-in that signing in is agreeing to the terms
    When I open the dashboard at "app.weft.sh"
    Then right under "Continue with GitHub" is "Look around the demo"
    And right under "Look around the demo" is "By signing in you agree to the terms"
    And on the sign-in screen "terms" leads to "https://weft.sh/terms"
    And I see "What we keep about you: Privacy"
    And on the sign-in screen "Privacy" leads to "https://weft.sh/privacy"
    And the sign-in screen has nothing to tick
    When the sign-in picture has come in
    Then axe finds nothing wrong at desktop and phone widths
    And the sign-in screen fits without sideways scroll at 320, 375 and 1280 in light and dark
    When the browser asks for the dark theme
    Then axe finds nothing wrong at desktop and phone widths

  Scenario: Nothing on the hosted Weft's sign-in screen moves when its picture comes late
    When the code of the sign-in picture comes late at "app.weft.sh", nothing on the sign-in screen moves

  Scenario: A Weft at any other address says nothing of the hosted one's terms
    When I open the dashboard at "app.weft.sh.example.com"
    Then I see "Continue with GitHub"
    And I see "Already use Weft?"
    And I do not see "By signing in you agree"
    And I do not see "What we keep about you"

  Scenario: A new team with no server is asked to add a server first, not dropped into New project
    Given octocat is a member of the team
    And onboarding guidance is fresh
    And the dashboard lists no servers or projects
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then I see "Get your first app live"
    And I see "Add your first server"
    And I see "Add a server"
    And the "New project" form is closed
    And nothing offers a cold empty project form first
    When I follow "Add a server"
    Then I am on the servers page

  Scenario: Skip for now hides the guided card for this browser
    Given octocat is a member of the team
    And onboarding guidance is fresh
    And the dashboard lists no servers or projects
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then I see "Get your first app live"
    When I skip first-run onboarding
    Then I do not see "Get your first app live"
    When I reload the dashboard
    Then I do not see "Get your first app live"

  Scenario: The first-run checklist advances as a server, project and ready deploy arrive, and Skip dismisses it
    Given octocat is a member of the team
    And onboarding guidance is fresh
    And the team has no projects for onboarding
    Given a server is connected
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then I see "Get your first app live"
    And I see "Connect GitHub & pick a repo"
    And I see "Pick a repository"
    Given the team has a project "onset" from "acme/onset"
    When I reload the dashboard
    Then I see "Deploy your first repo"
    Given "onset" has two ready deployments of "main"
    When I reload the dashboard
    Then I do not see "Get your first app live"
    And I see "Worth doing next"
    And I see "Add a custom domain"
    When I dismiss worth doing next
    Then I do not see "Worth doing next"

  Scenario: Each line of "Worth doing next" leads to the place it is done
    Given octocat is a member of the team
    And onboarding guidance is fresh
    And the team has a project "not-yet" from "acme/not-yet"
    And the team has a project "onward" from "acme/onward"
    And "onward" has a ready deployment of "main"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then worth doing next lists "Add a custom domain, Freeze production when idle, Invite a teammate"
    And I see "Let projects call each other privately: Networks"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And under worth doing next, "Add a custom domain" leads to the "Domains" tab of "onward"
    And under worth doing next, "Freeze production when idle" leads to the "Settings" tab of "onward"
    And under worth doing next, "Invite a teammate" leads to the team's members

  Scenario: "Worth doing next" passes over a project that answers no visitors
    Given octocat is a member of the team
    And onboarding guidance is fresh
    And the team has a project "aside" from "acme/aside"
    And "aside" runs only a worker
    And "aside" has a ready deployment of "main"
    And the team has a project "onward" from "acme/onward"
    And "onward" has a ready deployment of "main"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then worth doing next lists "Add a custom domain, Freeze production when idle, Invite a teammate"
    And under worth doing next, "Add a custom domain" leads to the "Domains" tab of "onward"
    And under worth doing next, "Freeze production when idle" leads to the "Settings" tab of "onward"

  Scenario: "Worth doing next" offers to freeze an app, not the static project before it
    Given octocat is a member of the team
    And onboarding guidance is fresh
    And the team has a project "aside" from "acme/aside"
    And "aside" was built from "main" as static files with no functions
    And the team has a project "onward" from "acme/onward"
    And "onward" has a ready deployment of "main"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then worth doing next lists "Add a custom domain, Freeze production when idle, Invite a teammate"
    And under worth doing next, "Add a custom domain" leads to the "Domains" tab of "aside"
    And under worth doing next, "Freeze production when idle" leads to the "Settings" tab of "onward"

  Scenario: What is done already is not worth doing next
    Given octocat is a member of the team
    And onboarding guidance is fresh
    And the team has a project "onward" from "acme/onward"
    And "onward" has a ready deployment of "main"
    And DNS answers "onward.example" with production's address
    And the team has a project "onward" with the domain "onward.example"
    And production of "onward" freezes after 30 idle minutes
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    Then worth doing next lists "Invite a teammate"

  Scenario: Picking a listed repository prefills the project name and shows a future URL
    Given octocat is a member of the team
    And a server is connected
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I install Weft's GitHub App on octocat's own repository "notes" from the new project form
    And I pick the repository "octocat/notes" on the new project form
    Then the project name is "notes"
    And I see "Will live at"
    And I see "notes-…….weft.localhost"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The new project form says no address where the control plane does not say its domain
    Given octocat is a member of the team
    And a server is connected
    And the control plane does not say the domain apps answer under
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I name the new project "notes"
    Then I do not see "Will live at"
    And the onboarding surfaces fit without sideways scroll at 375 and 1280 in light and dark

  Scenario: The new project form holds the longest name under a long domain
    Given octocat is a member of the team
    And a server is connected
    And the control plane says apps answer under "apps.platform.a-company-name.example.com"
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I name the new project "a-name-of-thirty-characters-ok"
    Then I see "a-name-of-thirty-characters-ok-…….apps.platform.a-company-name.example.com"
    And the onboarding surfaces fit without sideways scroll at 375 and 1280 in light and dark

  Scenario: Repository picker rows span the listbox left-to-right at every width
    Given octocat is a member of the team
    And a server is connected
    When I open the dashboard
    And I sign in with GitHub as "octocat"
    And I install Weft's GitHub App on "octocat"'s repositories "mes-admin mes-backend mes-qwik-lander" from the new project form
    Then the repository picker shows distinguishable names "mes-admin", "mes-backend" and "mes-qwik-lander" for owner "octocat"
    And every repository picker row spans the listbox with path left and badges right at 375, 390, 414, 768 and 1280
    And the repository picker fits without sideways scroll at 375, 390, 414, 768 and 1280

  Scenario: The first deploy opens build output, and a live URL has Copy and Open
    Given octocat is a member of the team
    And the team has a project "arrive" from "acme/arrive"
    And a server is connected
    And a server is building a deployment of "arrive" that has printed "weft:progress step=clone done" then "building"
    When I open the project "arrive" signed in as "octocat"
    Then the newest deployment's build output is open
    When the running build succeeds
    And I reload the project page
    Then the project header has Copy URL and Open for production
    And copying the production URL from the header says so
    And the onboarding surfaces fit without sideways scroll at 375 and 1280 in light and dark
